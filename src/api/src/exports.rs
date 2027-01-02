//! The functions `librexx` and `librexxapi` export, as the headers in
//! `include/` declare them.
//!
//! Each export's Rust type here is the type of its definition: the defining
//! crates (`correxxt-capi`, `correxxt-capi-rxapi`) coerce every definition to
//! it at compile time, so a definition whose signature drifts from its
//! declaration does not build. The header generator (`header.rs`) spells each
//! declaration from the same tokens, and the ABI dump (`tests/abi_dump.rs`)
//! measures the declared type of every export against the Rust type through a
//! C and a C++ compiler.

use std::ffi::{c_char, c_int, c_short};

use crate::layout::{
    CMember, CONSTRXSTRING, CSTRING, REXXPFN, RXSTRING, RXSYSEXIT, RexxInstance_, RexxOption,
    RexxReturnCode, RexxStemObject, RexxThreadContext_, SHVBLOCK, process_id_t, thread_id_t,
};

/// Where the headers declare an export.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Declared {
    /// In this file of `include/`.
    In(&'static str),
    /// In each platform's `rexxplatformapis.h`: its signature names a
    /// platform type.
    Platform,
    /// Nowhere: the library exports it, and no header declares it.
    Nowhere,
}

/// One exported function.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Export {
    /// Its name.
    pub name: &'static str,
    /// Where the headers declare it.
    pub declared: Declared,
    /// The upper-case macro that names it too, where there is one.
    pub alias: Option<&'static str>,
    /// The typedef of a pointer to it, where there is one.
    pub pointer: Option<&'static str>,
    /// Its declaration's parts: the tokens of its result's Rust type (`None`
    /// for none) and of each parameter's.
    pub declaration: CMember,
    /// Its documentation, which the header writes before its prototype.
    pub docs: &'static [&'static str],
}

/// Defines [`signatures`], [`EXPORTS`] and [`export_types`] from each
/// export's name, where it is declared, its alias and pointer typedef, and its
/// Rust type.
macro_rules! exports {
    ($(
        $(#[doc = $doc:literal])+
        $kind:ident $name:ident in $where:tt $(alias $alias:literal)? $(pointer $pointer:ident)?
            = extern $abi:literal fn($($arg:ty),* $(,)?) $(-> $ret:ty)?;
    )*) => {
        /// The Rust type of each export, under the export's name.
        pub mod signatures {
            use super::*;
            $(exports!(@signature $kind $(#[doc = $doc])+ $name
                = extern $abi fn($($arg),*) $(-> $ret)?);)*
        }

        /// Every exported function, in the order the headers declare them.
        pub const EXPORTS: &[Export] = &[$(Export {
            name: stringify!($name),
            declared: exports!(@where $where),
            alias: exports!(@option $($alias)?),
            pointer: exports!(@option $(stringify!($pointer))?),
            declaration: CMember::Function {
                returns: exports!(@option $(stringify!($ret))?),
                parameters: &[$(stringify!($arg)),*],
            },
            docs: &[$($doc),+],
        }),*];

        /// Each export's name and the Rust type it has, in the order of
        /// [`EXPORTS`].
        #[must_use]
        pub fn export_types() -> Vec<(&'static str, &'static str)> {
            vec![$((stringify!($name), std::any::type_name::<signatures::$name>())),*]
        }
    };
    (@signature forwarded $(#[doc = $doc:literal])+ $name:ident
        = extern $abi:literal fn($($arg:ty),*) $(-> $ret:ty)?) => {
        pub use correxxt_abi::exports::signatures::$name;
    };
    (@signature runtime $(#[doc = $doc:literal])+ $name:ident
        = extern $abi:literal fn($($arg:ty),*) $(-> $ret:ty)?) => {
        $(#[doc = $doc])+ pub type $name = unsafe extern $abi fn($($arg),*) $(-> $ret)?;
    };
    (@where platform) => { Declared::Platform };
    (@where undeclared) => { Declared::Nowhere };
    (@where $file:literal) => { Declared::In($file) };
    (@option) => { None };
    (@option $value:expr) => { Some($value) };
}

correxxt_abi::export_declarations!(exports);

/// Defines each pointer typedef whose parameters are spelled other than its
/// function's, and beside them [`SPELLED_POINTERS`] and
/// [`spelled_pointer_types`].
macro_rules! spelled_pointers {
    ($($(#[$meta:meta])* $name:ident = fn($($arg:ty),* $(,)?) $(-> $ret:ty)?;)*) => {
        $( $(#[$meta])* pub type $name = unsafe extern "C" fn($($arg),*) $(-> $ret)?; )*

        /// Each pointer typedef whose parameters are spelled other than its
        /// function's, and its declaration's parts.
        pub const SPELLED_POINTERS: &[(&str, CMember)] = &[$((
            stringify!($name),
            CMember::Function {
                returns: exports!(@option $(stringify!($ret))?),
                parameters: &[$(stringify!($arg)),*],
            },
        )),*];

        /// Each of [`SPELLED_POINTERS`] and the Rust type it has.
        #[must_use]
        pub fn spelled_pointer_types() -> Vec<(&'static str, &'static str)> {
            vec![$((stringify!($name), std::any::type_name::<$name>())),*]
        }
    };
}

spelled_pointers! {
    /// `PFNREXXREGISTERSUBCOMDLL`: the user area is not constant.
    PFNREXXREGISTERSUBCOMDLL = fn(CSTRING, CSTRING, CSTRING, *mut c_char, usize) -> RexxReturnCode;
    /// `PFNREXXREGISTERSUBCOMEXE`: the user area is not constant.
    PFNREXXREGISTERSUBCOMEXE = fn(CSTRING, REXXPFN, *mut c_char) -> RexxReturnCode;
    /// `PFNREXXREGISTEREXITDLL`: the user area is not constant.
    PFNREXXREGISTEREXITDLL = fn(CSTRING, CSTRING, CSTRING, *mut c_char, usize) -> RexxReturnCode;
    /// `PFNREXXREGISTEREXITEXE`: the user area is not constant.
    PFNREXXREGISTEREXITEXE = fn(CSTRING, REXXPFN, *mut c_char) -> RexxReturnCode;
    /// `PFNREXXCREATEQUEUE`: the last parameter is a size, not a pointer to
    /// the flag the function sets.
    PFNREXXCREATEQUEUE = fn(*mut c_char, usize, CSTRING, usize) -> RexxReturnCode;
    /// `PFNREXXOPENQUEUE`: the last parameter is a size, not a pointer to the
    /// flag the function sets.
    PFNREXXOPENQUEUE = fn(CSTRING, usize) -> RexxReturnCode;
}

/// Each pointer typedef, its declaration's parts and the Rust type it has: a
/// pointer to its function, or the type [`SPELLED_POINTERS`] gives it.
#[must_use]
pub fn pointer_types() -> Vec<(&'static str, CMember, &'static str)> {
    let spelled = spelled_pointer_types();
    EXPORTS
        .iter()
        .zip(export_types())
        .filter_map(|(export, (_, rust))| {
            let pointer = export.pointer?;
            Some(
                match SPELLED_POINTERS
                    .iter()
                    .position(|(name, _)| *name == pointer)
                {
                    Some(at) => (pointer, SPELLED_POINTERS[at].1, spelled[at].1),
                    None => (pointer, export.declaration, rust),
                },
            )
        })
        .collect()
}

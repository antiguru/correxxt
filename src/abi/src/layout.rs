// The C language spellings of the declared types are part of the ABI.
#![allow(non_camel_case_types, non_snake_case)]

//! C layouts needed by both the native API runtime and the classic forwarder.

use std::ffi::{c_char, c_int, c_void};

/// Defines each type the header declares by `typedef` as a name for another
/// type, and beside them, in the table `$table`, each name with the tokens of
/// the Rust type it stands for, from which the header generator (`header.rs`)
/// spells the C declaration.
#[doc(hidden)]
#[macro_export]
macro_rules! c_typedefs {
    ($table:ident: $($(#[$meta:meta])* $name:ident = $ty:ty;)*) => {
        $( $(#[$meta])* pub type $name = $ty; )*

        /// Each typedef, as the header names it, and the tokens of its Rust
        /// type, in declaration order.
        pub const $table: &[(&str, &str)] = &[$((stringify!($name), stringify!($ty))),*];
    };
}

c_typedefs! {
    C_TYPEDEFS:
    /// `wholenumber_t`.
    wholenumber_t = isize;
    /// `stringsize_t`.
    stringsize_t = usize;
    /// `logical_t`.
    logical_t = usize;
    /// `CSTRING`.
    CSTRING = *const c_char;
    /// `POINTER`.
    POINTER = *mut c_void;
    /// `RexxReturnCode`.
    RexxReturnCode = c_int;
}

/// `REXXPFN`. Its C declaration differs by platform, so it is in the header
/// generator's per-platform table rather than in [`C_TYPEDEFS`].
pub type REXXPFN = *mut c_void;

/// The system time used by the Windows classic queue API.
#[cfg(windows)]
#[repr(C)]
pub struct RexxLegacyQueueTime {
    pub year: u16,
    pub month: u16,
    pub weekday: u16,
    pub day: u16,
    pub hours: u16,
    pub minutes: u16,
    pub seconds: u16,
    pub milliseconds: u16,
}

/// The legacy Unix queue timestamp.
#[cfg(not(windows))]
pub type RexxLegacyQueueTime = REXXDATETIME;

/// How the header spells the type of one struct field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CSpelling {
    /// From the tokens of the field's Rust type, through the header generator.
    Rust(&'static str),
    /// As given: the C type is narrower than the Rust one, which holds it as an
    /// untyped pointer.
    C(&'static str),
}

/// One field of a `repr(C)` struct as the header declares it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CField {
    /// The field's C name.
    pub name: &'static str,
    /// Its C type.
    pub ty: CSpelling,
    /// Its documentation, one line per item; empty for a member of the value
    /// union, whose documentation the header writes from its name.
    pub docs: &'static [&'static str],
}

/// The documentation and fields of a struct declared in the C headers.
pub struct CLayout {
    /// The struct's Rust documentation, one line per item.
    pub docs: &'static [&'static str],
    /// The fields in C declaration order.
    pub fields: &'static [CField],
}

/// Defines a `repr(C)` struct and captures its documentation and fields in
/// [`CLayout`]. Each field's C name is its Rust name unless `=> "name"`
/// follows the type, and its C type is spelled from the Rust type's tokens
/// unless `as "type"` gives it.
#[doc(hidden)]
#[macro_export]
macro_rules! c_struct {
    (
        $(#[doc = $doc:literal])+
        #[repr(C)]
        $(#[$meta:meta])*
        pub struct $Name:ident {
            $(
                $(#[doc = $field_doc:literal])*
                pub $field:ident : $ty:ty $(=> $c_name:literal)? $(as $c_type:literal)?
            ),* $(,)?
        }
    ) => {
        $(#[doc = $doc])+
        #[repr(C)]
        $(#[$meta])*
        pub struct $Name {
            $( $(#[doc = $field_doc])* pub $field: $ty, )*
        }

        impl $Name {
            /// The documentation and fields used by the C header generator.
            pub const C_LAYOUT: $crate::layout::CLayout = $crate::layout::CLayout {
                docs: &[$($doc),+],
                fields: Self::C_FIELDS,
            };

            /// Each field as the header declares it, in order.
            pub const C_FIELDS: &'static [$crate::layout::CField] = &[$($crate::layout::CField {
                name: $crate::c_struct!(@name $field $($c_name)?),
                ty: $crate::c_struct!(@type $ty $(, $c_type)?),
                docs: &[$($field_doc),*],
            }),*];
        }
    };
    (@name $field:ident) => { stringify!($field) };
    (@name $field:ident $c_name:literal) => { $c_name };
    (@type $ty:ty) => { $crate::layout::CSpelling::Rust(stringify!($ty)) };
    (@type $ty:ty, $c_type:literal) => { $crate::layout::CSpelling::C($c_type) };
}

c_struct! {
    /// A counted byte string with a writable buffer. See r[native.header.rxstring].
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct RXSTRING {
        /// The length of the string in bytes. Where the string is a buffer handed out to be
        /// filled, the buffer's size until the result is written.
        pub strlength: usize,
        /// The address of the string's first byte, in a writable buffer; NULL stands for no
        /// string. See r[native.header.rxstring].
        pub strptr: *mut c_char,
    }
}

c_struct! {
    /// A counted byte string with a read-only buffer. See r[native.header.rxstring].
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct CONSTRXSTRING {
        /// The length of the string in bytes.
        pub strlength: usize,
        /// The address of the string's first byte, which the receiver only reads unless a request
        /// says it writes it, as `RXSHV_NEXTV` writes `SHVBLOCK`'s `shvname`; NULL stands for no
        /// string. See r[native.header.rxstring].
        pub strptr: *const c_char,
    }
}

c_struct! {
    /// The timestamp returned by the extended queue pull. See r[native.header.queue-time].
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct RexxQueueTime {
        /// The hour the item was queued, 0 to 23, in the API service's local time.
        /// `RexxPullFromQueue` sets it.
        pub hours: u16,
        /// The minute the item was queued, 0 to 59. `RexxPullFromQueue` sets it.
        pub minutes: u16,
        /// The second the item was queued. `RexxPullFromQueue` sets it.
        pub seconds: u16,
        /// The fraction of the second in hundredths, which `RexxPullFromQueue` sets to 0.
        /// See r[native.header.queue-time].
        pub hundredths: u16,
        /// The day of the month the item was queued, 1 to 31. `RexxPullFromQueue` sets it.
        pub day: u16,
        /// The month the item was queued, counted from 0 for January. `RexxPullFromQueue`
        /// sets it.
        pub month: u16,
        /// The year the item was queued, counted from 1900. `RexxPullFromQueue` sets it.
        pub year: u16,
        /// The day of the week the item was queued, counted from 0 for Sunday.
        /// `RexxPullFromQueue` sets it.
        pub weekday: u16,
        /// The fraction of the second in microseconds, which `RexxPullFromQueue` sets to 0.
        pub microseconds: u32,
        /// The day of the year the item was queued, counted from 0. `RexxPullFromQueue`
        /// sets it.
        pub yearday: u32,
    }
}

c_struct! {
    /// The Unix timestamp returned by the classic queue pull.
    /// See r[native.header.queue-time].
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct REXXDATETIME {
        /// The hour the item was queued, 0 to 23, in the API service's local time.
        /// `RexxPullQueue` sets it.
        pub hours: u16,
        /// The minute the item was queued, 0 to 59. `RexxPullQueue` sets it.
        pub minutes: u16,
        /// The second the item was queued. `RexxPullQueue` sets it.
        pub seconds: u16,
        /// The fraction of the second in hundredths, which `RexxPullQueue` sets to 0. See
        /// r[native.header.queue-time].
        pub hundredths: u16,
        /// The day of the month the item was queued, 1 to 31. `RexxPullQueue` sets it.
        pub day: u16,
        /// The month the item was queued, counted from 0 for January. `RexxPullQueue` sets
        /// it.
        pub month: u16,
        /// The year the item was queued, counted from 1900. `RexxPullQueue` sets it.
        pub year: u16,
        /// The day of the week the item was queued, counted from 0 for Sunday.
        /// `RexxPullQueue` sets it.
        pub weekday: u16,
        /// The fraction of the second in microseconds, which `RexxPullQueue` sets to 0.
        pub microseconds: usize,
        /// The day of the year the item was queued, counted from 0. `RexxPullQueue` sets
        /// it.
        pub yearday: usize,
        /// `RexxPullQueue` sets it to 1 with the other fields when it hands back an item; a pull
        /// that hands back none leaves the struct as it was.
        pub valid: u16,
    }
}

//! What the TLS and DTLS classes share: the certificates and keys files
//! hold, the settings of a `TLSOptions` object, and the `rustls`
//! configurations those settings make.
//!
//! - [`der`]: the reader of DER every structure here is read with.
//! - [`x509`]: what a certificate holds, and PEM text.
//! - [`pkcs12`]: PKCS#12 keystores and encrypted keys.
//! - [`exercise`]: the entry points of the fuzz targets in `fuzz/`.
//! - [`files`]: the files `TLSOptions~trust` and `~certificate` read.
//! - [`failure`]: what a failed handshake or connection says.
//! - [`settings`]: the settings, which belong to no TLS library.
//! - [`config`]: the settings as `rustls` configurations, and the
//!   verification of certificates.

pub(crate) mod config;
pub(crate) mod der;
pub(crate) mod exercise;
pub(crate) mod failure;
pub(crate) mod files;
pub(crate) mod pkcs12;
pub(crate) mod settings;
pub(crate) mod x509;

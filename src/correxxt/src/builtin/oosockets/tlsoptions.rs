//! The `TLSOptions` class's natives, as `spec/src/oosockets/tlsoptions.md`
//! specifies them. An object's settings ([`Settings`]) are its native state:
//! nothing of them, a key or a password least of all, is a variable a
//! program can reach.

use std::path::PathBuf;

use correxxt_api::callbacks::Surface as _;
use correxxt_core::{Body, ExtensionFields, ExtensionState, HeldBytes, NativeState, ObjRef};
use rustls_pki_types::{CertificateDer, CertificateRevocationListDer};

use super::error;
use super::network::check_count;
use super::tls::files::{self, FileError};
use super::tls::settings::{ClientAuth, Own, Settings, Version};
use super::tls::{config, x509};
use crate::error::Raised;
use crate::{Failure, Interp};

type Answered = Result<Option<ObjRef>, Failure>;

/// The lists of a `TLSOptions` object's settings, of which a copy has its
/// own (`r[oosockets.tlsoptions.copy]`).
#[derive(Clone, Debug, Default)]
struct Lists {
    trusted: Vec<CertificateDer<'static>>,
    own: Vec<Own>,
    pins: Vec<[u8; 32]>,
    /// The revocation lists of each `revocationList`, in the order given.
    revocation: Vec<Vec<CertificateRevocationListDer<'static>>>,
}

/// The native state of a `TLSOptions` object. A copy of the object has
/// all of it as its own (`r[oosockets.tlsoptions.copy]`).
#[derive(Clone, Debug, HeldBytes)]
struct Held {
    #[held(skip = "the setters grow it unrecorded")]
    lists: Lists,
    #[held(plain)]
    client_auth: ClientAuth,
    #[held(skip = "the setters replace it unrecorded")]
    protocols: Vec<Vec<u8>>,
    /// The oldest version taken and the newest spoken; the oldest is never
    /// the newer (`r[oosockets.tlsoptions.minversion]`).
    #[held(plain)]
    min_version: Version,
    #[held(plain)]
    max_version: Version,
}

impl Default for Held {
    /// The settings of `new` (`r[oosockets.tlsoptions.new]`).
    fn default() -> Held {
        let settings = Settings::default();
        Held {
            lists: Lists::default(),
            client_auth: settings.client_auth,
            protocols: settings.protocols,
            min_version: settings.min_version,
            max_version: settings.max_version,
        }
    }
}

impl Held {
    /// The settings as they are now.
    fn settings(&self) -> Settings {
        let lists = &self.lists;
        Settings {
            trusted: lists.trusted.clone(),
            own: lists.own.clone(),
            client_auth: self.client_auth,
            pins: lists.pins.clone(),
            revocation_lists: lists.revocation.iter().flatten().cloned().collect(),
            revocation_sources: lists.revocation.len(),
            protocols: self.protocols.clone(),
            min_version: self.min_version,
            max_version: self.max_version,
        }
    }
}

impl ExtensionFields for Held {
    fn clone_fields(&self) -> Box<dyn ExtensionFields> {
        Box::new(self.clone())
    }
}

/// The settings of `object`, where it is a `TLSOptions` object.
pub(crate) fn settings(interp: &Interp, object: ObjRef) -> Option<Settings> {
    match interp.heap.get(object).map(|object| &object.body) {
        Some(Body::Instance {
            native: Some(native),
            ..
        }) => match &**native {
            NativeState::Extension(state) => state.downcast_ref::<Held>().map(Held::settings),
            _ => None,
        },
        _ => None,
    }
}

/// Runs `change` on the native state of `receiver`.
fn change<R>(
    interp: &mut Interp,
    receiver: ObjRef,
    change: impl FnOnce(&mut Held) -> R,
) -> Result<R, Failure> {
    let held = match interp.heap.get_mut(receiver).map(|object| &mut object.body) {
        Some(Body::Instance {
            native: Some(native),
            ..
        }) => match &mut **native {
            NativeState::Extension(state) => state.downcast_mut::<Held>(),
            _ => None,
        },
        _ => None,
    };
    match held {
        Some(held) => Ok(change(held)),
        None => Err(Raised::receiver_kind("TLSOptions").into()),
    }
}

/// The settings of `receiver`, which must be a `TLSOptions` object.
fn read(interp: &mut Interp, receiver: ObjRef) -> Result<Settings, Failure> {
    change(interp, receiver, |held| held.settings())
}

/// A new `Array` of strings.
fn string_array(interp: &mut Interp, items: Vec<Vec<u8>>) -> ObjRef {
    let frame = interp.roots.activity_mut().push_frame();
    let mut slots = Vec::with_capacity(items.len());
    for item in items {
        let value = interp.text_built(item);
        interp.roots.activity_mut().push_temp(value);
        slots.push(Some(value));
    }
    let array = interp.new_array(&slots);
    interp.roots.activity_mut().pop_frame(frame);
    array
}

/// The string value of an optional argument, `default` where omitted.
fn text_or(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    index: usize,
    default: &[u8],
) -> Result<Vec<u8>, Failure> {
    match args.get(index).copied().flatten() {
        Some(value) => interp.string_representation(value),
        None => Ok(default.to_vec()),
    }
}

/// The path a file argument names, relative to the current directory.
/// The null string names no file.
fn path(interp: &Interp, file: &[u8]) -> PathBuf {
    if file.is_empty() {
        return PathBuf::new();
    }
    let full = crate::paths::normalize_bytes(file, interp.cwd_bytes());
    crate::paths::os_path(&full).to_path_buf()
}

/// The 48.4 of a file that cannot be used: `cannot use FILE: why`
/// (`r[oosockets.tlsoptions.files.errors]`).
fn unusable(file: &[u8], why: &FileError) -> Failure {
    let mut what = b"cannot use ".to_vec();
    what.extend_from_slice(file);
    what.extend_from_slice(b": ");
    what.extend_from_slice(why.words().as_bytes());
    error::raise_tls(what)
}

/// The items of an `Array` argument, each its string value, holes left out.
/// `None` where the argument is not an `Array`.
fn array_items(interp: &mut Interp, value: ObjRef) -> Result<Option<Vec<Vec<u8>>>, Failure> {
    if crate::redirect::is_string(interp, value)
        || !interp.is_instance_of_rexx_class(value, b"ARRAY")
    {
        return Ok(None);
    }
    let caller = interp.caller();
    let items = interp
        .send_message(value, b"ALLITEMS", None, &[], caller)?
        .unwrap_or(ObjRef::NIL);
    let frame = interp.roots.activity_mut().push_frame();
    interp.roots.activity_mut().push_temp(items);
    let slots: Vec<ObjRef> = interp
        .array_slots(items)
        .map(|slots| slots.iter().flatten().copied().collect())
        .unwrap_or_default();
    let mut texts = Vec::with_capacity(slots.len());
    let mut failed = None;
    for item in slots {
        match interp.string_representation(item) {
            Ok(text) => texts.push(text),
            Err(error) => {
                failed = Some(error);
                break;
            }
        }
    }
    interp.roots.activity_mut().pop_frame(frame);
    match failed {
        Some(error) => Err(error),
        None => Ok(Some(texts)),
    }
}

// --- new ---------------------------------------------------------------------

/// `init`: settings with nothing trusted explicitly, no certificate, no pin,
/// no application protocol, `clientCertificate` `none`, `minVersion` `1.2`
/// and `maxVersion` `1.3` (`r[oosockets.tlsoptions.new]`).
pub(crate) fn init(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let Some(Body::Instance { native, .. }) =
        interp.heap.get_mut(receiver).map(|object| &mut object.body)
    else {
        return Err(Raised::receiver_kind("TLSOptions").into());
    };
    if native.is_some() {
        return Err(Raised::receiver_kind("TLSOptions").into());
    }
    *native = Some(Box::new(NativeState::Extension(ExtensionState::new(
        Box::new(Held::default()),
    ))));
    Ok(None)
}

// --- trust ---------------------------------------------------------------------

/// `trust(file [, password])`: trusts the certificates of a file
/// (`r[oosockets.tlsoptions.trust]`). It answers nothing.
pub(crate) fn trust(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 1, 2)?;
    read(interp, receiver)?;
    let file = interp.string_representation(args[0].unwrap_or(ObjRef::NIL))?;
    let password = text_or(interp, args, 1, b"")?;
    let certificates =
        files::trusted(&path(interp, &file), &password).map_err(|why| unusable(&file, &why))?;
    change(interp, receiver, |held| {
        held.lists.trusted.extend(certificates);
    })?;
    Ok(None)
}

/// `revocationList(file)`: adds the revocation lists of a file, which the
/// verifiers check the other end's certificates against
/// (`r[oosockets.tlsoptions.revocationlist]`). It answers nothing.
pub(crate) fn revocation_list(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 1, 1)?;
    read(interp, receiver)?;
    let file = interp.string_representation(args[0].unwrap_or(ObjRef::NIL))?;
    let lists =
        files::revocation_lists(&path(interp, &file)).map_err(|why| unusable(&file, &why))?;
    change(interp, receiver, |held| held.lists.revocation.push(lists))?;
    Ok(None)
}

/// `trusted`: the certificates trusted explicitly, each its DER
/// (`r[oosockets.tlsoptions.trusted]`).
pub(crate) fn trusted(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let settings = read(interp, receiver)?;
    let items = settings
        .trusted
        .iter()
        .map(|der| der.as_ref().to_vec())
        .collect();
    Ok(Some(string_array(interp, items)))
}

/// `identity`: the certificates this end presents, each its DER, in the
/// order they were given. A method of the package's own, which code outside
/// it cannot send (`r[oosockets.tlsoptions.identity]`).
pub(crate) fn identity(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let settings = read(interp, receiver)?;
    let items = settings
        .own
        .iter()
        .filter_map(|own| own.chain.first())
        .map(|der| der.as_ref().to_vec())
        .collect();
    Ok(Some(string_array(interp, items)))
}

// --- certificate -----------------------------------------------------------------

/// 88.917 for a `names` argument that is not DNS names.
fn not_names(found: Option<&[u8]>) -> Failure {
    let text = match found {
        Some(found) => {
            let mut text =
                b"must be DNS names (a leading \"*.\" for any one label); found \"".to_vec();
            text.extend_from_slice(found);
            text.push(b'"');
            text
        }
        None => b"must have at least one name".to_vec(),
    };
    Raised::syntax(88, 917, vec![b"names".to_vec(), text]).into()
}

/// Whether `name` is a DNS name a server presents a certificate for
/// (`r[oosockets.tlsoptions.certificate.names]`): labels of letters, digits
/// and hyphens, at most 253 characters without a dot at its end, maybe
/// `*.` before them.
fn dns_name(name: &[u8]) -> bool {
    let name = name.strip_suffix(b".").unwrap_or(name);
    let labels = name.strip_prefix(b"*.").unwrap_or(name);
    name.len() <= 253
        && labels.split(|byte| *byte == b'.').all(|label| {
            !label.is_empty()
                && label
                    .iter()
                    .all(|byte| byte.is_ascii_alphanumeric() || *byte == b'-')
        })
}

/// `certificate(file [, password [, names]])`: adds a certificate this end
/// presents, with its key (`r[oosockets.tlsoptions.certificate]`). It
/// answers nothing.
pub(crate) fn certificate(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 1, 3)?;
    read(interp, receiver)?;
    let file = interp.string_representation(args[0].unwrap_or(ObjRef::NIL))?;
    let password = text_or(interp, args, 1, b"")?;
    // `.nil` is taken as an omitted `names`. The names are checked before the
    // file is read, as every argument is before the work.
    let names = match args
        .get(2)
        .copied()
        .flatten()
        .filter(|value| *value != ObjRef::NIL)
    {
        Some(value) => {
            let names = match array_items(interp, value)? {
                Some(names) => names,
                None => vec![interp.string_representation(value)?],
            };
            if names.is_empty() {
                return Err(not_names(None));
            }
            if let Some(bad) = names.iter().find(|name| !dns_name(name)) {
                return Err(not_names(Some(bad)));
            }
            Some(names)
        }
        None => None,
    };
    let identity =
        files::identity(&path(interp, &file), &password).map_err(|why| unusable(&file, &why))?;
    if let Err(problem) = config::check_identity(&identity.chain, &identity.key) {
        let why = match problem {
            rustls::Error::InconsistentKeys(_) => FileError::KeyMismatch,
            _ => FileError::KeyUnreadable(None),
        };
        return Err(unusable(&file, &why));
    }
    let names = names.unwrap_or_else(|| {
        x509::read(&identity.chain[0])
            .map(|fields| {
                fields
                    .names
                    .iter()
                    .filter_map(|name| match name {
                        x509::AltName::Dns(name) => Some(name.clone()),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    });
    let own = Own::new(identity.chain, identity.key, names);
    change(interp, receiver, |held| held.lists.own.push(own))?;
    Ok(None)
}

// --- clientCertificate, minVersion ---------------------------------------------------

/// `clientCertificate`: `none`, `request` or `require`
/// (`r[oosockets.tlsoptions.clientcertificate]`).
pub(crate) fn client_certificate(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let mode = read(interp, receiver)?.client_auth;
    Ok(Some(interp.text(mode.word().as_bytes())))
}

/// `clientCertificate=`: one of the three words in any case, else 88.916
/// (`r[oosockets.tlsoptions.clientcertificate]`).
pub(crate) fn set_client_certificate(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 1, 1)?;
    read(interp, receiver)?;
    let word = interp.string_representation(args[0].unwrap_or(ObjRef::NIL))?;
    let Some(mode) = ClientAuth::from_word(&word) else {
        return Err(Raised::syntax(
            88,
            916,
            vec![
                b"clientCertificate".to_vec(),
                b"\"none\", \"request\", \"require\"".to_vec(),
                word,
            ],
        )
        .into());
    };
    change(interp, receiver, |held| held.client_auth = mode)?;
    Ok(None)
}

/// `minVersion`: `1.2` or `1.3` (`r[oosockets.tlsoptions.minversion]`).
pub(crate) fn min_version(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let version = read(interp, receiver)?.min_version;
    Ok(Some(interp.text(version.word().as_bytes())))
}

/// `maxVersion`: `1.2` or `1.3` (`r[oosockets.tlsoptions.maxversion]`).
pub(crate) fn max_version(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let version = read(interp, receiver)?.max_version;
    Ok(Some(interp.text(version.word().as_bytes())))
}

/// The version the argument of the setter `name` names, else 88.916
/// (`r[oosockets.tlsoptions.versions]`).
fn version_argument(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    name: &str,
) -> Result<Version, Failure> {
    let word = interp.string_representation(args[0].unwrap_or(ObjRef::NIL))?;
    Version::from_word(&word).ok_or_else(|| {
        Raised::syntax(
            88,
            916,
            vec![name.as_bytes().to_vec(), b"\"1.2\", \"1.3\"".to_vec(), word],
        )
        .into()
    })
}

/// 88.917 for the setter `name` given `found`, which would be `relation`
/// the other end of the versions, the attribute `other` with `limit`
/// (`r[oosockets.tlsoptions.minversion]`).
fn crossed(name: &str, found: Version, relation: &str, other: &str, limit: Version) -> Failure {
    let text = format!(
        "must not be {relation} {other} ({}); found {}",
        limit.word(),
        found.word()
    );
    Raised::syntax(88, 917, vec![name.as_bytes().to_vec(), text.into_bytes()]).into()
}

/// `minVersion=`: a version, not above `maxVersion` (88.916, 88.917)
/// (`r[oosockets.tlsoptions.minversion]`).
pub(crate) fn set_min_version(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 1, 1)?;
    let newest = read(interp, receiver)?.max_version;
    let version = version_argument(interp, args, "minVersion")?;
    if version > newest {
        return Err(crossed(
            "minVersion",
            version,
            "above",
            "maxVersion",
            newest,
        ));
    }
    change(interp, receiver, |held| held.min_version = version)?;
    Ok(None)
}

/// `maxVersion=`: a version, not below `minVersion` (88.916, 88.917)
/// (`r[oosockets.tlsoptions.maxversion]`).
pub(crate) fn set_max_version(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 1, 1)?;
    let oldest = read(interp, receiver)?.min_version;
    let version = version_argument(interp, args, "maxVersion")?;
    if version < oldest {
        return Err(crossed(
            "maxVersion",
            version,
            "below",
            "minVersion",
            oldest,
        ));
    }
    change(interp, receiver, |held| held.max_version = version)?;
    Ok(None)
}

// --- protocols -------------------------------------------------------------------

/// `protocols`: the application protocols, a new `Array` each time
/// (`r[oosockets.tlsoptions.protocols]`).
pub(crate) fn protocols(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let items = read(interp, receiver)?.protocols;
    Ok(Some(string_array(interp, items)))
}

/// `protocols=`: an `Array` of names of 1 to 255 bytes, each its string
/// value (88.914, 88.917) (`r[oosockets.tlsoptions.protocols]`).
pub(crate) fn set_protocols(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 1, 1)?;
    read(interp, receiver)?;
    let Some(names) = array_items(interp, args[0].unwrap_or(ObjRef::NIL))? else {
        return Err(Raised::syntax(88, 914, vec![b"protocols".to_vec(), b"Array".to_vec()]).into());
    };
    if let Some(bad) = names.iter().find(|name| !(1..=255).contains(&name.len())) {
        let mut found = b"must be names of 1 to 255 bytes; found \"".to_vec();
        found.extend_from_slice(bad);
        found.push(b'"');
        return Err(Raised::syntax(88, 917, vec![b"protocols".to_vec(), found]).into());
    }
    change(interp, receiver, |held| held.protocols = names)?;
    Ok(None)
}

// --- pin -------------------------------------------------------------------------

/// The SHA-256 fingerprint `text` is: 64 hexadecimal digits in either case,
/// once any blanks, tabs and colons, wherever they are, are dropped
/// (`r[oosockets.tlsoptions.pin]`).
fn fingerprint(text: &[u8]) -> Option<[u8; 32]> {
    let digits: Vec<u8> = text
        .iter()
        .copied()
        .filter(|byte| !matches!(byte, b' ' | b'\t' | b':'))
        .collect();
    if digits.len() != 64 {
        return None;
    }
    let mut bytes = [0u8; 32];
    for (byte, pair) in bytes.iter_mut().zip(digits.chunks(2)) {
        let pair = std::str::from_utf8(pair).ok()?;
        if !pair.bytes().all(|digit| digit.is_ascii_hexdigit()) {
            return None;
        }
        *byte = u8::from_str_radix(pair, 16).ok()?;
    }
    Some(bytes)
}

/// `pin(fingerprint)`: pins a certificate's fingerprint. Anything else is
/// 88.917 (`r[oosockets.tlsoptions.pin]`). It answers nothing.
pub(crate) fn pin(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 1, 1)?;
    read(interp, receiver)?;
    let text = interp.string_representation(args[0].unwrap_or(ObjRef::NIL))?;
    let Some(pinned) = fingerprint(&text) else {
        let mut found = b"must be a SHA-256 fingerprint, 64 hexadecimal digits; found ".to_vec();
        found.extend_from_slice(&text);
        return Err(Raised::syntax(88, 917, vec![b"fingerprint".to_vec(), found]).into());
    };
    change(interp, receiver, |held| held.lists.pins.push(pinned))?;
    Ok(None)
}

/// `pins`: the fingerprints pinned, in upper case, a new `Array` each time
/// (`r[oosockets.tlsoptions.pins]`).
pub(crate) fn pins(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let items = read(interp, receiver)?
        .pins
        .iter()
        .map(|pin| x509::hex(pin).into_bytes())
        .collect();
    Ok(Some(string_array(interp, items)))
}

// --- string ----------------------------------------------------------------------

/// `count` things, `one` or its plural with an `s`: `1 pin`, `2 pins`.
fn counted(count: usize, one: &str) -> String {
    if count == 1 {
        format!("1 {one}")
    } else {
        format!("{count} {one}s")
    }
}

/// The settings in a line, as `string` says them
/// (`r[oosockets.tlsoptions.string]`): the versions, what is trusted and the
/// stapling always, then this end's certificates, the clients' certificate,
/// the revocation lists, the pins and the application protocols where they
/// are set. No file and
/// no password is in it.
fn line(settings: &Settings) -> Vec<u8> {
    let mut parts = vec![if settings.min_version == settings.max_version {
        format!("TLS {}", settings.min_version.word())
    } else {
        format!(
            "TLS {}-{}",
            settings.min_version.word(),
            settings.max_version.word()
        )
    }];
    parts.push(if settings.trusted.is_empty() {
        "trust: system".to_owned()
    } else {
        format!("trust: {}", counted(settings.trusted.len(), "certificate"))
    });
    if !settings.own.is_empty() {
        parts.push(format!(
            "own: {}",
            counted(settings.own.len(), "certificate")
        ));
    }
    if settings.client_auth != ClientAuth::None {
        parts.push(format!(
            "client certificate: {}",
            settings.client_auth.word()
        ));
    }

    if settings.revocation_sources > 0 {
        parts.push(counted(settings.revocation_sources, "revocation list"));
    }
    // The package has no setting of stapling: the line says that setting's
    // default.
    parts.push("stapling: request".to_owned());
    if !settings.pins.is_empty() {
        parts.push(counted(settings.pins.len(), "pin"));
    }
    let mut line = parts.join(", ").into_bytes();
    if !settings.protocols.is_empty() {
        line.extend_from_slice(b", protocols: ");
        line.extend_from_slice(&settings.protocols.join(&b' '));
    }
    line
}

/// `string`: the settings in a line (`r[oosockets.tlsoptions.string]`).
pub(crate) fn string(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let settings = read(interp, receiver)?;
    Ok(Some(interp.text_built(line(&settings))))
}

#[cfg(test)]
mod tests;

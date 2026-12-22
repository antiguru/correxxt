//! The `Certificate` class's natives, as `spec/src/oosockets/certificate.md`
//! specifies them: `init`, which reads the certificate into the object's
//! variables, and the class method `fingerprintOf`.
//!
//! The attributes are the package's `::ATTRIBUTE` getters of those
//! variables, so a `Certificate` the socket classes make (`make`) is the same
//! as one a program makes.

use correxxt_api::callbacks::Surface as _;
use correxxt_core::ObjRef;

use super::network::check_count;
use super::tls::x509;
use crate::Loud;
use crate::error::Raised;
use crate::{Failure, Interp};

type Answered = Result<Option<ObjRef>, Failure>;

/// 88.917 for data that is not a certificate (`r[oosockets.certificate.new]`).
fn not_a_certificate() -> Failure {
    Raised::syntax(
        88,
        917,
        vec![
            b"data".to_vec(),
            b"must be a certificate (DER or PEM)".to_vec(),
        ],
    )
    .into()
}

/// `init(data)`: the certificate whose DER or PEM text `data` is
/// (`r[oosockets.certificate.new]`).
pub(crate) fn init(
    interp: &mut Interp,
    receiver: ObjRef,
    scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 1, 1)?;
    let data = interp.string_representation(args[0].unwrap_or(ObjRef::NIL))?;
    let der = x509::certificate_der(&data).ok_or_else(not_a_certificate)?;
    fill(interp, receiver, scope, &der)?;
    Ok(None)
}

/// A new `Certificate` for the certificate whose DER is `der`, which
/// [`x509::read`] reads, or `None` where it does not.
pub(crate) fn make(interp: &mut Interp, der: &[u8]) -> Result<Option<ObjRef>, Failure> {
    if x509::read(der).is_none() {
        return Ok(None);
    }
    let Some(class) = interp.find_class(b"CERTIFICATE", true) else {
        return Err(Loud::scheduler_inconsistency("oosockets.cls has no Certificate").into());
    };
    let object = crate::dispatch::new_bare_instance(interp, class)?;
    let frame = interp.roots.activity_mut().push_frame();
    interp.roots.activity_mut().push_temp(object);
    let filled = fill(interp, object, class, der);
    interp.roots.activity_mut().pop_frame(frame);
    filled.map(|()| Some(object))
}

/// Sets the variables of `object`'s pool for `scope` (the `Certificate`
/// class) from the certificate `der` (`r[oosockets.certificate.fields]`).
fn fill(interp: &mut Interp, object: ObjRef, scope: ObjRef, der: &[u8]) -> Result<(), Failure> {
    let Some(fields) = x509::read(der) else {
        return Err(not_a_certificate());
    };
    let frame = interp.roots.activity_mut().push_frame();
    let filled = fill_rooted(interp, object, scope, der, &fields);
    interp.roots.activity_mut().pop_frame(frame);
    filled
}

fn fill_rooted(
    interp: &mut Interp,
    object: ObjRef,
    scope: ObjRef,
    der: &[u8],
    fields: &x509::Fields,
) -> Result<(), Failure> {
    let owner = interp.pool_owner(object)?;
    let set = |interp: &mut Interp, variable: &[u8], value: ObjRef| {
        interp.roots.activity_mut().push_temp(value);
        interp.set_pool_variable(owner, scope, variable, value);
    };
    let value = interp.text(der);
    set(interp, b"DER", value);
    let value = interp.text_built(x509::hex(&x509::sha256(der)).into_bytes());
    set(interp, b"FINGERPRINT", value);
    let value = interp.text_built(x509::pem(der));
    set(interp, b"PEM", value);
    let value = interp.text_built(x509::hex(&fields.serial).into_bytes());
    set(interp, b"SERIAL", value);
    for (variable, name) in [
        (&b"SUBJECT"[..], &fields.subject),
        (b"ISSUER", &fields.issuer),
    ] {
        let text = x509::name_text(name).unwrap_or_default();
        let value = interp.text_built(text);
        set(interp, variable, value);
    }
    let mut slots = Vec::with_capacity(fields.names.len());
    for name in &fields.names {
        let value = interp.text_built(name.text());
        interp.roots.activity_mut().push_temp(value);
        slots.push(Some(value));
    }
    let value = interp.new_array(&slots);
    set(interp, b"NAMES", value);
    for (variable, moment) in [
        (&b"NOTBEFORE"[..], fields.not_before),
        (b"NOTAFTER", fields.not_after),
    ] {
        let value = date_time(interp, &moment)?;
        set(interp, variable, value);
    }
    Ok(())
}

/// A `DateTime` for `moment`, in UTC.
fn date_time(interp: &mut Interp, moment: &x509::Moment) -> Result<ObjRef, Failure> {
    let Some(class) = interp.find_class(b"DATETIME", true) else {
        return Err(Loud::scheduler_inconsistency("no DateTime class").into());
    };
    let iso = interp.text_built(moment.iso().into_bytes());
    interp.roots.activity_mut().push_temp(iso);
    // Offset 0, as the moment is in UTC (`r[oosockets.certificate.fields]`);
    // `fromIsoDate` without an offset takes the host's.
    let offset = crate::builtin::native_args::number(interp, 0);
    interp.roots.activity_mut().push_temp(offset);
    let caller = interp.caller();
    Ok(interp
        .send_message(
            class,
            b"FROMISODATE",
            None,
            &[Some(iso), Some(offset)],
            caller,
        )?
        .unwrap_or(ObjRef::NIL))
}

/// `fingerprintOf(der)`: the SHA-256 hash of a string, in upper-case
/// hexadecimal (`r[oosockets.certificate.fingerprintof]`).
pub(crate) fn fingerprint_of(
    interp: &mut Interp,
    _receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 1, 1)?;
    let data = interp.string_representation(args[0].unwrap_or(ObjRef::NIL))?;
    Ok(Some(
        interp.text_built(x509::hex(&x509::sha256(&data)).into_bytes()),
    ))
}

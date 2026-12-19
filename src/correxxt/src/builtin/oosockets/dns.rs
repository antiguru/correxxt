//! `Network~lookup`, the settings it asks the name servers by
//! (`nameServers`, `nameServerTimeout`, `nameServerAttempts`), and the
//! `DNSRecord` objects it answers, as `spec/src/oosockets/dns.md` specifies
//! them.
//!
//! - [`wire`]: names, the question and the reading of an answer.
//! - [`servers`]: the servers and settings of the system and of the tests.
//! - [`ask`]: the asking of the servers, which parks only the caller.

pub(crate) mod ask;
pub(crate) mod servers;
pub(crate) mod wire;

use std::net::SocketAddr;

use correxxt_api::callbacks::Surface as _;
use correxxt_core::ObjRef;
use correxxt_num::Number;

use super::address;
use super::error::{self, Layer, Subject};
use super::network::{self, check_count};
use super::wait::{self, EndMark};
use crate::Loud;
use crate::error::Raised;
use crate::{Failure, Interp};
use ask::{Asking, Failed, Step};
use wire::{Record, Value};

type Answered = Result<Option<ObjRef>, Failure>;

/// What a lookup holds across its waits: the name as given, which its
/// errors are about, and the asking.
struct Held {
    name: Vec<u8>,
    asking: Asking,
}

/// The type argument (`r[oosockets.dns.lookup.type]`): one of the named
/// types in any case, or a number of digits alone from 1 to 65535 (88.907),
/// not one of the numbers that are no records to ask for (88.917); anything
/// else 88.916.
fn type_argument(interp: &mut Interp, value: ObjRef) -> Result<u16, Failure> {
    let text = address::text_argument(interp, value)?;
    if !text.is_empty() && text.iter().all(u8::is_ascii_digit) {
        let number = text.iter().try_fold(0u32, |number, digit| {
            number.checked_mul(10)?.checked_add(u32::from(digit - b'0'))
        });
        let Some(kind) = number
            .and_then(|number| u16::try_from(number).ok())
            .filter(|kind| *kind >= 1)
        else {
            return Err(Raised::syntax(
                88,
                907,
                vec![b"type".to_vec(), b"1".to_vec(), b"65535".to_vec(), text],
            )
            .into());
        };
        if wire::REFUSED.contains(&kind) {
            let mut found = b"must be the number of a type of records; found \"".to_vec();
            found.extend_from_slice(&text);
            found.push(b'"');
            return Err(Raised::syntax(88, 917, vec![b"type".to_vec(), found]).into());
        }
        return Ok(kind);
    }
    if let Some((_, kind)) = wire::NAMED
        .iter()
        .find(|(name, _)| name.as_bytes().eq_ignore_ascii_case(&text))
    {
        return Ok(*kind);
    }
    let listed =
        b"\"A\", \"AAAA\", \"CNAME\", \"MX\", \"NS\", \"PTR\", \"SRV\", \"TXT\" or a type's number";
    Err(Raised::syntax(88, 916, vec![b"type".to_vec(), listed.to_vec(), text]).into())
}

/// 88.917 for a name that is not one.
fn not_a_name(name: &[u8]) -> Failure {
    let mut found = b"must be a domain name; found \"".to_vec();
    found.extend_from_slice(name);
    found.push(b'"');
    Raised::syntax(88, 917, vec![b"name".to_vec(), found]).into()
}

/// The servers, the wait for each and the rounds a lookup begun now goes
/// by: each as set, else as the tests' variable or the system says
/// (`r[oosockets.dns.servers]`).
fn effective(interp: &Interp) -> (Vec<SocketAddr>, std::time::Duration, u32) {
    let standing = servers::standing(interp);
    let servers = interp.name_servers.clone().unwrap_or(standing.servers);
    let wait = interp
        .name_server_timeout
        .as_ref()
        .map_or(standing.timeout.1, |(_, wait)| *wait);
    let attempts = interp.name_server_attempts.unwrap_or(standing.attempts);
    (servers, wait, attempts)
}

/// `lookup(name, type [, timeout])`: the records of a name of one type, from
/// the name servers (`r[oosockets.dns.lookup]`).
pub(crate) fn lookup(
    interp: &mut Interp,
    _receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 2, 3)?;
    let name = address::host_argument(interp, args[0].unwrap_or(ObjRef::NIL), "name")?;
    let kind = type_argument(interp, args[1].unwrap_or(ObjRef::NIL))?;
    let timeout = wait::timeout_argument(interp, args.get(2).copied().flatten(), "timeout")?;
    let labels = match wire::ptr_address(&name).filter(|_| kind == wire::PTR) {
        Some(address) => wire::reverse_name(address),
        None => wire::parse_name(&name).ok_or_else(|| not_a_name(&name))?,
    };
    let with_edns = wire::question(0, &labels, kind, true);
    let without = wire::question(0, &labels, kind, false);
    // The class of the records is found now, while the method's package is
    // the running one, and kept across the waits.
    let Some(class) = interp.find_class(b"DNSRECORD", true) else {
        return Err(Loud::scheduler_inconsistency("oosockets.cls has no DNSRecord").into());
    };
    let (servers, wait_each, attempts) = effective(interp);
    let deadline = wait::deadline(interp, network::lookup_limit(interp, timeout));
    let asking = Asking::new(
        labels,
        kind,
        [with_edns, without],
        servers,
        wait_each,
        attempts,
        deadline,
    );
    drive(interp, class, Box::new(Held { name, asking }))
}

/// Steps the lookup on, and answers, raises, or parks until it can step
/// again; `class` is `DNSRecord`, kept across the waits.
fn drive(interp: &mut Interp, class: ObjRef, mut held: Box<Held>) -> Answered {
    let now = interp.now();
    match held.asking.step(now) {
        Step::Answered(records) => Ok(Some(record_array(interp, class, &records)?)),
        Step::Failed(failed) => Err(failure(&failed, &held.name)),
        Step::Wait { polls, until } => wait::park(
            interp,
            wait::Wait {
                polls,
                deadline: until,
                mark: EndMark::unregistered(),
                kept: class,
            },
            held,
            resume,
        ),
    }
}

/// [`drive`]'s continuation once a wait has ended: a halt answers `.nil`
/// (the `HALT` condition follows at the caller's line), anything else steps
/// again.
fn resume(interp: &mut Interp, class: ObjRef) -> Answered {
    let (ended, held) = wait::take(interp)?;
    let Ok(held) = held.downcast::<Held>() else {
        return Err(Loud::scheduler_inconsistency(
            "a DNS lookup resumed with another wait's state",
        )
        .into());
    };
    if ended.halted {
        return Ok(Some(ObjRef::NIL));
    }
    drive(interp, class, held)
}

/// The `SYNTAX` 48.3 of a lookup that failed: about the name as given, or
/// about the server whose socket failed.
fn failure(failed: &Failed, name: &[u8]) -> Failure {
    match failed {
        Failed::Named(error) => {
            let hosts = [name.to_vec()];
            error::raise(
                Layer::Socket,
                error,
                Subject {
                    hosts: &hosts,
                    port: None,
                },
            )
        }
        Failed::At(error, server) => {
            let hosts = [address::Address::of_socket(server).text().into_bytes()];
            let port = server.port().to_string().into_bytes();
            error::raise(
                Layer::Socket,
                error,
                Subject {
                    hosts: &hosts,
                    port: Some(&port),
                },
            )
        }
    }
}

/// An `Array` of a `DNSRecord` of `class` for each of `records`.
fn record_array(interp: &mut Interp, class: ObjRef, records: &[Record]) -> Result<ObjRef, Failure> {
    let frame = interp.roots.activity_mut().push_frame();
    let made = record_objects(interp, class, records);
    let answer = made.map(|made| interp.new_array(&made));
    interp.roots.activity_mut().pop_frame(frame);
    answer
}

/// The attributes only some types have.
const OF_A_TYPE: [&[u8]; 8] = [
    b"ADDRESS",
    b"HOST",
    b"PREFERENCE",
    b"PRIORITY",
    b"WEIGHT",
    b"PORT",
    b"STRINGS",
    b"TEXT",
];

/// A number as a string.
fn number(interp: &mut Interp, value: impl ToString) -> ObjRef {
    interp.text_built(value.to_string().into_bytes())
}

/// A `DNSRecord` of `class` for each of `records`, each rooted as a
/// temporary of the caller's root frame (`r[oosockets.dns.record]`): every
/// attribute set, those not of the record's type to `.nil`.
fn record_objects(
    interp: &mut Interp,
    class: ObjRef,
    records: &[Record],
) -> Result<Vec<Option<ObjRef>>, Failure> {
    let mut made = Vec::with_capacity(records.len());
    for record in records {
        let object = crate::dispatch::new_bare_instance(interp, class)?;
        interp.roots.activity_mut().push_temp(object);
        let owner = interp.pool_owner(object)?;
        let set = |interp: &mut Interp, variable: &[u8], value: ObjRef| {
            interp.roots.activity_mut().push_temp(value);
            interp.set_pool_variable(owner, class, variable, value);
        };
        for variable in OF_A_TYPE {
            set(interp, variable, ObjRef::NIL);
        }
        let value = interp.text_built(wire::name_text(&record.owner));
        set(interp, b"NAME", value);
        let value = interp.text_built(record.type_text().into_bytes());
        set(interp, b"TYPE", value);
        let value = number(interp, record.ttl);
        set(interp, b"TTL", value);
        let value = interp.text_built(record.data_text());
        set(interp, b"DATA", value);
        let value = interp.text(&record.rdata);
        set(interp, b"RDATA", value);
        match &record.value {
            Value::Address(address) => {
                let value = interp.text_built(wire::address_text(*address).into_bytes());
                set(interp, b"ADDRESS", value);
            }
            Value::Host(host) => {
                let value = interp.text_built(wire::name_text(host));
                set(interp, b"HOST", value);
            }
            Value::Mx { preference, host } => {
                let value = number(interp, preference);
                set(interp, b"PREFERENCE", value);
                let value = interp.text_built(wire::name_text(host));
                set(interp, b"HOST", value);
            }
            Value::Srv {
                priority,
                weight,
                port,
                target,
            } => {
                for (variable, field) in [
                    (&b"PRIORITY"[..], priority),
                    (b"WEIGHT", weight),
                    (b"PORT", port),
                ] {
                    let value = number(interp, field);
                    set(interp, variable, value);
                }
                let value = interp.text_built(wire::name_text(target));
                set(interp, b"HOST", value);
            }
            Value::Txt(strings) => {
                let frame = interp.roots.activity_mut().push_frame();
                let mut slots = Vec::with_capacity(strings.len());
                for string in strings {
                    let value = interp.text(string);
                    interp.roots.activity_mut().push_temp(value);
                    slots.push(Some(value));
                }
                let array = interp.new_array(&slots);
                interp.roots.activity_mut().pop_frame(frame);
                set(interp, b"STRINGS", array);
                let value = interp.text_built(strings.concat());
                set(interp, b"TEXT", value);
            }
            Value::Other => {}
        }
        made.push(Some(object));
    }
    Ok(made)
}

/// `nameServers`: an `Array` of the servers `lookup` asks, each a string, a
/// new one each time (`r[oosockets.dns.nameservers.get]`).
pub(crate) fn name_servers(
    interp: &mut Interp,
    _receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let (servers, _, _) = effective(interp);
    let frame = interp.roots.activity_mut().push_frame();
    let mut slots = Vec::with_capacity(servers.len());
    for server in &servers {
        let value = interp.text_built(servers::server_text(server).into_bytes());
        interp.roots.activity_mut().push_temp(value);
        slots.push(Some(value));
    }
    let array = interp.new_array(&slots);
    interp.roots.activity_mut().pop_frame(frame);
    Ok(Some(array))
}

/// 88.917 for a `nameServers` that is not a collection of servers.
fn not_servers(found: Vec<u8>) -> Failure {
    Raised::syntax(88, 917, vec![b"nameServers".to_vec(), found]).into()
}

/// `nameServers=`: a collection of servers, at least one, each an address
/// and maybe a port; or `.nil` for the system's again. Anything else is
/// 88.917, and leaves the servers as they were
/// (`r[oosockets.dns.nameservers.set]`).
pub(crate) fn set_name_servers(
    interp: &mut Interp,
    _receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 1, 1)?;
    let value = args[0].unwrap_or(ObjRef::NIL);
    if value == ObjRef::NIL {
        interp.name_servers = None;
        return Ok(None);
    }
    if crate::redirect::is_string(interp, value)
        || !interp.is_instance_of_rexx_class(value, b"COLLECTION")
    {
        let mut found = b"must be .nil or a collection of name servers; found ".to_vec();
        found.extend_from_slice(&interp.string_representation(value)?);
        return Err(not_servers(found));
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
    let mut servers = Vec::with_capacity(slots.len());
    let mut failed = None;
    for (index, item) in slots.iter().enumerate() {
        let string = crate::redirect::is_string(interp, *item);
        let text = match interp.string_representation(*item) {
            Ok(text) => text,
            Err(error) => {
                failed = Some(error);
                break;
            }
        };
        match servers::server_item(&text).filter(|_| string) {
            Some(server) => servers.push(server),
            None => {
                let mut found = format!(
                    "item {} must be an address, or an address and a port; found ",
                    index + 1
                )
                .into_bytes();
                found.extend_from_slice(&text);
                failed = Some(not_servers(found));
                break;
            }
        }
    }
    interp.roots.activity_mut().pop_frame(frame);
    if let Some(failed) = failed {
        return Err(failed);
    }
    if servers.is_empty() {
        return Err(not_servers(b"must not be an empty collection".to_vec()));
    }
    interp.name_servers = Some(servers);
    Ok(None)
}

/// `nameServerTimeout`: the seconds each server is waited for, as set, else
/// as the tests' variable or the system says
/// (`r[oosockets.dns.nameservertimeout]`).
pub(crate) fn name_server_timeout(
    interp: &mut Interp,
    _receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let text = match interp.name_server_timeout.as_ref() {
        Some((text, _)) => text.clone(),
        None => servers::standing(interp).timeout.0,
    };
    Ok(Some(interp.text_built(text)))
}

/// `nameServerTimeout=`: a number of seconds above 0, or `.nil` for the
/// system's again; not a number and 0 are 88.917, a negative number 88.925
/// (`r[oosockets.dns.nameservertimeout.set]`).
pub(crate) fn set_name_server_timeout(
    interp: &mut Interp,
    _receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 1, 1)?;
    let value = args[0].unwrap_or(ObjRef::NIL);
    if value == ObjRef::NIL {
        interp.name_server_timeout = None;
        return Ok(None);
    }
    let limit = wait::seconds(interp, value, "nameServerTimeout")?;
    let text = interp.to_text(value).into_owned();
    let wait = match limit {
        Some(wait)
            if wait.is_zero() && Number::parse_bytes(&text).is_some_and(|n| n.signum() == 0) =>
        {
            let mut found = b"must be .nil or a number of seconds above 0; found ".to_vec();
            found.extend_from_slice(&text);
            return Err(Raised::syntax(88, 917, vec![b"nameServerTimeout".to_vec(), found]).into());
        }
        // A positive number below the clock's smallest step is that step.
        Some(wait) => wait.max(std::time::Duration::from_nanos(1)),
        None => std::time::Duration::MAX,
    };
    interp.name_server_timeout = Some((text, wait));
    Ok(None)
}

/// `nameServerAttempts`: the rounds `lookup` makes, as set, else as the
/// tests' variable or the system says (`r[oosockets.dns.nameserverattempts]`).
pub(crate) fn name_server_attempts(
    interp: &mut Interp,
    _receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let rounds = interp
        .name_server_attempts
        .unwrap_or_else(|| servers::standing(interp).attempts);
    Ok(Some(number(interp, rounds)))
}

/// The most rounds a program may set.
const MOST_ROUNDS: i64 = 100;

/// `nameServerAttempts=`: a whole number from 1 to 100, or `.nil` for the
/// system's again; not a whole number is 88.905, one out of range 88.907
/// (`r[oosockets.dns.nameserverattempts.set]`).
pub(crate) fn set_name_server_attempts(
    interp: &mut Interp,
    _receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 1, 1)?;
    let value = args[0].unwrap_or(ObjRef::NIL);
    if value == ObjRef::NIL {
        interp.name_server_attempts = None;
        return Ok(None);
    }
    let text = address::text_argument(interp, value)?;
    let Some(rounds) = address::whole(&text) else {
        return Err(Raised::syntax(88, 905, vec![b"nameServerAttempts".to_vec(), text]).into());
    };
    let Some(rounds) = u32::try_from(rounds)
        .ok()
        .filter(|_| (1..=MOST_ROUNDS).contains(&rounds))
    else {
        return Err(Raised::syntax(
            88,
            907,
            vec![
                b"nameServerAttempts".to_vec(),
                b"1".to_vec(),
                MOST_ROUNDS.to_string().into_bytes(),
                text,
            ],
        )
        .into());
    };
    interp.name_server_attempts = Some(rounds);
    Ok(None)
}

#[cfg(test)]
mod tests;

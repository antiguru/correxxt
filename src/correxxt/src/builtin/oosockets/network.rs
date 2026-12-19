//! The `Network` class's methods for names and interfaces, and the
//! `NetworkInterface` objects `interfaces` answers, as
//! `spec/src/oosockets/network.md` specifies them.
//!
//! Each is a native method of the `oosockets` library, bound by
//! `oosockets.cls` as an unguarded class method, so a lookup that waits in
//! one activity holds up no other activity's call of `Network`.

use correxxt_api::callbacks::Surface as _;
use correxxt_core::ObjRef;

use super::address::{self, Address};
use super::error::{self, Layer, NetError, Subject};
use super::lookup::{self, Answer, Question, Unanswered};
use super::wait::{self, Limit};
use crate::Loud;
use crate::error::Raised;
use crate::{Failure, Interp};

type Answered = Result<Option<ObjRef>, Failure>;

/// 93.902 past `most` arguments, 93.901 where fewer than `least` were
/// passed, and 93.903 for a required one omitted.
pub(crate) fn check_count(
    args: &[Option<ObjRef>],
    least: usize,
    most: usize,
) -> Result<(), Failure> {
    if args.len() > most {
        return Err(Raised::too_many_method_arguments(most).into());
    }
    if args.len() < least {
        return Err(Raised::not_enough_method_arguments(least).into());
    }
    if let Some(position) = args.iter().take(least).position(Option::is_none) {
        return Err(Raised::syntax(93, 903, vec![(position + 1).to_string().into_bytes()]).into());
    }
    Ok(())
}

/// The limit of a lookup: its own timeout where the call gave one, else
/// `Network~lookupTimeout` (`r[oosockets.network.lookuptimeout.limits]`).
pub(crate) fn lookup_limit(interp: &Interp, own: Option<Limit>) -> Limit {
    match own {
        Some(limit) => limit,
        None => interp.lookup_timeout.as_ref().and_then(|(_, limit)| *limit),
    }
}

/// The host or address argument and the timeout of `resolve`,
/// `canonicalName` and `hostName`.
fn name_and_timeout(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    name: &str,
) -> Result<(Vec<u8>, Option<Limit>), Failure> {
    check_count(args, 1, 2)?;
    let value = args[0].unwrap_or(ObjRef::NIL);
    let host = address::host_argument(interp, value, name)?;
    let timeout = wait::timeout_argument(interp, args.get(1).copied().flatten(), "timeout")?;
    Ok((host, timeout))
}

/// An `Array` of strings.
fn strings(interp: &mut Interp, items: &[Vec<u8>]) -> ObjRef {
    let frame = interp.roots.activity_mut().push_frame();
    let mut slots = Vec::with_capacity(items.len());
    for item in items {
        let value = interp.text(item);
        interp.roots.activity_mut().push_temp(value);
        slots.push(Some(value));
    }
    let array = interp.new_array(&slots);
    interp.roots.activity_mut().pop_frame(frame);
    array
}

/// The texts of `addresses`.
fn texts(addresses: &[Address]) -> Vec<Vec<u8>> {
    addresses
        .iter()
        .map(|address| address.text().into_bytes())
        .collect()
}

/// What a lookup of `host` that has no answer raises: its failure, or a
/// timeout. A halt answers `.nil`, and the `HALT` condition follows.
fn unanswered(why: Unanswered, host: &[u8]) -> Answered {
    let hosts = [host.to_vec()];
    let subject = Subject {
        hosts: &hosts,
        port: None,
    };
    match why {
        Unanswered::Failed(failure) => Err(error::raise(Layer::Socket, &failure, subject)),
        Unanswered::TimedOut => Err(error::raise(Layer::Socket, &NetError::timed_out(), subject)),
        Unanswered::Halted => Ok(Some(ObjRef::NIL)),
    }
}

/// The host a continuation was handed.
fn held_host(held: Box<dyn std::any::Any + Send>) -> Result<Vec<u8>, Failure> {
    held.downcast::<Vec<u8>>()
        .map(|host| *host)
        .map_err(|_| Loud::scheduler_inconsistency("a lookup resumed without its host").into())
}

fn wrong_answer() -> Failure {
    Loud::scheduler_inconsistency("a lookup answered another question").into()
}

/// `resolve(host [, timeout])`: the addresses of a host as strings, IPv6 and
/// IPv4 (`r[oosockets.network.resolve]`). An address is its own answer.
pub(crate) fn resolve(
    interp: &mut Interp,
    _receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    let (host, timeout) = name_and_timeout(interp, args, "host")?;
    if let Some(address) = Address::parse(&host) {
        return Ok(Some(strings(interp, &texts(&[address]))));
    }
    let deadline = wait::deadline(interp, lookup_limit(interp, timeout));
    lookup::ask(
        interp,
        Question::Addresses(host.clone()),
        deadline,
        ObjRef::NIL,
        Box::new(host),
        |interp, answer, _kept, held| {
            let host = held_host(held)?;
            match answer {
                Ok(Answer::Addresses(found)) => Ok(Some(strings(interp, &texts(&found)))),
                Ok(_) => Err(wrong_answer()),
                Err(why) => unanswered(why, &host),
            }
        },
    )
}

/// `canonicalName(host [, timeout])`: the name the resolver gives as the
/// host's canonical one (`r[oosockets.network.canonicalname]`). An address is
/// its own canonical name, in the form addresses are shown.
pub(crate) fn canonical_name(
    interp: &mut Interp,
    _receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    let (host, timeout) = name_and_timeout(interp, args, "host")?;
    if let Some(address) = Address::parse(&host) {
        return Ok(Some(interp.text(address.text().as_bytes())));
    }
    let deadline = wait::deadline(interp, lookup_limit(interp, timeout));
    lookup::ask(
        interp,
        Question::Canonical(host.clone()),
        deadline,
        ObjRef::NIL,
        Box::new(host),
        name_answered,
    )
}

/// A name a lookup answered, or why it has none.
fn name_answered(
    interp: &mut Interp,
    answer: Result<Answer, Unanswered>,
    _kept: ObjRef,
    held: Box<dyn std::any::Any + Send>,
) -> Answered {
    let host = held_host(held)?;
    match answer {
        Ok(Answer::Name(name)) => Ok(Some(interp.text(&name))),
        Ok(_) => Err(wrong_answer()),
        Err(why) => unanswered(why, &host),
    }
}

/// `hostName(address [, timeout])`: the name of an address by a reverse
/// lookup, or the address where it has none (`r[oosockets.network.hostname]`).
/// A host name is not taken: 88.917.
pub(crate) fn host_name(
    interp: &mut Interp,
    _receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    let (text, timeout) = name_and_timeout(interp, args, "address")?;
    let Some(address) = Address::parse(&text) else {
        let mut found = b"must be an IPv4 or IPv6 address; found \"".to_vec();
        found.extend_from_slice(&text);
        found.push(b'"');
        return Err(Raised::syntax(88, 917, vec![b"address".to_vec(), found]).into());
    };
    let deadline = wait::deadline(interp, lookup_limit(interp, timeout));
    lookup::ask(
        interp,
        Question::Name(address),
        deadline,
        ObjRef::NIL,
        Box::new(text),
        name_answered,
    )
}

/// `localHostName`: this machine's name as the system has it
/// (`r[oosockets.network.localhostname]`).
pub(crate) fn local_host_name(
    interp: &mut Interp,
    _receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    #[cfg(unix)]
    let name = rustix::system::uname().nodename().to_bytes().to_vec();
    #[cfg(windows)]
    let name = crate::builtin::rxsock_sys::hostname().map_err(|errno| {
        error::raise(
            Layer::Socket,
            &NetError::os(errno),
            Subject {
                hosts: &[],
                port: None,
            },
        )
    })?;
    Ok(Some(interp.text_built(name)))
}

/// `lookupTimeout`: the limit of the lookups without one of their own, as it
/// was set, or `.nil` (`r[oosockets.network.lookuptimeout]`).
pub(crate) fn lookup_timeout(
    interp: &mut Interp,
    _receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let value = match interp.lookup_timeout.as_ref() {
        Some((text, _)) => {
            let text = text.clone();
            interp.text_built(text)
        }
        None => ObjRef::NIL,
    };
    Ok(Some(value))
}

/// `lookupTimeout=`: a number of seconds, at least 0, or `.nil`; it counts
/// for every lookup begun from then on, in every activity of the
/// interpreter (`r[oosockets.network.lookuptimeout.set]`).
pub(crate) fn set_lookup_timeout(
    interp: &mut Interp,
    _receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 1, 1)?;
    let value = args[0].unwrap_or(ObjRef::NIL);
    if value == ObjRef::NIL {
        interp.lookup_timeout = None;
        return Ok(None);
    }
    let limit = wait::seconds(interp, value, "lookupTimeout")?;
    let text = interp.to_text(value).into_owned();
    interp.lookup_timeout = Some((text, limit));
    Ok(None)
}

/// One interface as the system lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Interface {
    pub(crate) name: String,
    pub(crate) index: u32,
    pub(crate) up: bool,
    pub(crate) loopback: bool,
    pub(crate) multicast: bool,
    pub(crate) addresses: Vec<Address>,
}

/// This machine's interfaces, in the order the system lists them, each with
/// its addresses in that order; an IPv6 link-local address has its
/// interface as its zone.
#[cfg(unix)]
pub(crate) fn system_interfaces() -> Result<Vec<Interface>, NetError> {
    use nix::net::if_::InterfaceFlags;
    let listed = nix::ifaddrs::getifaddrs()
        .map_err(|errno| NetError::os(std::io::Error::from(errno).raw_os_error().unwrap_or(0)))?;
    let mut interfaces: Vec<Interface> = Vec::new();
    for entry in listed {
        let at = match interfaces
            .iter()
            .position(|known| known.name == entry.interface_name)
        {
            Some(at) => at,
            None => {
                let index = address::interface_index(&entry.interface_name).unwrap_or(0);
                interfaces.push(Interface {
                    name: entry.interface_name.clone(),
                    index,
                    up: entry.flags.contains(InterfaceFlags::IFF_UP),
                    loopback: entry.flags.contains(InterfaceFlags::IFF_LOOPBACK),
                    multicast: entry.flags.contains(InterfaceFlags::IFF_MULTICAST),
                    addresses: Vec::new(),
                });
                interfaces.len() - 1
            }
        };
        let Some(storage) = entry.address else {
            continue;
        };
        let socket = if let Some(v4) = storage.as_sockaddr_in() {
            std::net::SocketAddr::V4(std::net::SocketAddrV4::from(*v4))
        } else if let Some(v6) = storage.as_sockaddr_in6() {
            std::net::SocketAddr::V6(std::net::SocketAddrV6::from(*v6))
        } else {
            continue;
        };
        let interface = &mut interfaces[at];
        let mut found = Address::of_socket(&socket);
        if let std::net::IpAddr::V6(v6) = found.ip
            && v6.is_unicast_link_local()
            && found.zone == 0
        {
            found.zone = interface.index;
        }
        if !interface.addresses.contains(&found) {
            interface.addresses.push(found);
        }
    }
    Ok(interfaces)
}

/// Windows lists its interfaces through a call no safe crate offers.
#[cfg(windows)]
pub(crate) fn system_interfaces() -> Result<Vec<Interface>, NetError> {
    Err(NetError {
        what: "the interfaces cannot be listed on this system".to_owned(),
        name: "ENOSYS".to_owned(),
        number: 0,
        text: String::new(),
        place: error::Place::Socket,
        kind: error::Kind::Other,
    })
}

/// The interfaces, or the 48.3 their listing raised.
fn listed_interfaces() -> Result<Vec<Interface>, Failure> {
    system_interfaces().map_err(|failure| {
        error::raise(
            Layer::Socket,
            &failure,
            Subject {
                hosts: &[b"interfaces".to_vec()],
                port: None,
            },
        )
    })
}

/// The addresses of the interfaces that are up, in the system's order,
/// those of loopback interfaces last.
pub(crate) fn local_address_list(interfaces: &[Interface]) -> Vec<Address> {
    let up = interfaces.iter().filter(|interface| interface.up);
    let (loopback, other): (Vec<&Interface>, Vec<&Interface>) =
        up.partition(|interface| interface.loopback);
    other
        .into_iter()
        .chain(loopback)
        .flat_map(|interface| interface.addresses.iter().copied())
        .collect()
}

/// `localAddresses`: the addresses of this machine's interfaces that are
/// up (`r[oosockets.network.localaddresses]`).
pub(crate) fn local_addresses(
    interp: &mut Interp,
    _receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let interfaces = listed_interfaces()?;
    let found = local_address_list(&interfaces);
    Ok(Some(strings(interp, &texts(&found))))
}

/// The truth values as strings.
fn truth(interp: &mut Interp, value: bool) -> ObjRef {
    interp.text(if value { b"1" } else { b"0" })
}

/// `interfaces`: an `Array` of `NetworkInterface` objects, one for each of
/// this machine's interfaces (`r[oosockets.network.interfaces]`).
pub(crate) fn interfaces(
    interp: &mut Interp,
    _receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let listed = listed_interfaces()?;
    let Some(class) = interp.find_class(b"NETWORKINTERFACE", true) else {
        return Err(Loud::scheduler_inconsistency("oosockets.cls has no NetworkInterface").into());
    };
    let frame = interp.roots.activity_mut().push_frame();
    let made = interface_objects(interp, class, &listed);
    let answer = made.map(|made| interp.new_array(&made));
    interp.roots.activity_mut().pop_frame(frame);
    answer.map(Some)
}

/// A `NetworkInterface` of `class` for each of `listed`, each rooted as a
/// temporary of the caller's root frame; the condition a `NEW` raised, or
/// 91.999 where it answered nothing.
fn interface_objects(
    interp: &mut Interp,
    class: ObjRef,
    listed: &[Interface],
) -> Result<Vec<Option<ObjRef>>, Failure> {
    let mut made = Vec::with_capacity(listed.len());
    for interface in listed {
        let caller = interp.caller();
        let object = interp
            .send_message(class, b"NEW", None, &[], caller)?
            .ok_or_else(|| Raised::no_result(b"NEW"))?;
        interp.roots.activity_mut().push_temp(object);
        let owner = interp.pool_owner(object)?;
        let name = interp.text(interface.name.as_bytes());
        interp.set_pool_variable(owner, class, b"NAME", name);
        let index = interp.text(interface.index.to_string().as_bytes());
        interp.set_pool_variable(owner, class, b"INDEX", index);
        for (variable, value) in [
            (&b"UP"[..], interface.up),
            (b"LOOPBACK", interface.loopback),
            (b"MULTICAST", interface.multicast),
        ] {
            let value = truth(interp, value);
            interp.set_pool_variable(owner, class, variable, value);
        }
        let addresses = strings(interp, &texts(&interface.addresses));
        interp.set_pool_variable(owner, class, b"ADDRESSES", addresses);
        made.push(Some(object));
    }
    Ok(made)
}

#[cfg(test)]
mod tests;

---
element: "Network"
kind: class
deviations: [222]
---

# Network and NetworkInterface

The `Network` class of [the ooSockets package](index.md) looks up names and
addresses and tells what the machine's own names, addresses and interfaces
are; a `NetworkInterface` is one of those interfaces. Every method on this page
is a class method of `Network`, sent to the class itself. What the machine's
interfaces and addresses are depends on the machine, so that the examples show
only what holds on every one.

## Names and addresses

r[oosockets.network.resolve]
`resolve(host [, timeout])` returns an array of the host's addresses as
strings, each once, IPv6 and IPv4 in the order the resolver gives them, and an
address as the only item for an address. A host that is the null string raises
`SYNTAX 88.908` ([the deviation rule](r:oosockets.network.deviation.222)). A
host that is not found raises
`SYNTAX 48.3` with the error name the resolver gives, `EAI_NONAME` for a name
no name server knows. The host is required (`93.901`), and arguments past the
timeout raise `93.902`.

```rexx
a = .Network~resolve("::FFFF:127.0.0.1")
say a~class~id a~items a[1]
call try '.Network~resolve()'
call try '.Network~resolve("::1", 1, 2)'
exit
try:
  signal on syntax name bad
  interpret arg(1)
  return
bad: say condition("o")~code
  return
::requires "oosockets.cls"
```

```output
Array 1 127.0.0.1
93.901
93.902
```

r[oosockets.network.canonicalname]
`canonicalName(host [, timeout])` returns the name the resolver gives as the
host's canonical name, the host itself where it gives none, and for an address
the address as the package shows it.

```rexx
say .Network~canonicalName("0X7F000001")
::requires "oosockets.cls"
```

```output
127.0.0.1
```

r[oosockets.network.hostname]
`hostName(address [, timeout])` returns the name of an address by a reverse
lookup, and the address as the package shows it where it has no name. The
argument must be an address: a name raises `SYNTAX 88.917`. A reverse lookup
is a lookup: the [join](r:oosockets.index.lookups.join) and
[limit](r:oosockets.index.lookups.limit) rules count it, and its timeout
limits it.

```rexx
signal on syntax
say .Network~hostName("localhost")
syntax: say condition("o")~code
::requires "oosockets.cls"
```

```output
88.917
```

## The machine

r[oosockets.network.localhostname]
`localHostName` returns the machine's name as the system has it, without a
lookup. It takes no argument (`93.902`), and neither do `localAddresses` and
`interfaces`.

```rexx
say .Network~localHostName \== ""
signal on syntax
say .Network~localHostName(1)
syntax: say condition("o")~code
::requires "oosockets.cls"
```

```output
1
93.902
```

r[oosockets.network.localaddresses]
`localAddresses` returns an array of the addresses of the machine's interfaces
that are up, as the package shows addresses, in the order the system lists
them, but with those of the loopback interfaces last.

```rexx
last = .Network~localAddresses~lastItem
say last == "127.0.0.1" | last == "::1"
::requires "oosockets.cls"
```

```output
1
```

r[oosockets.network.interfaces]
`interfaces` returns an array of `NetworkInterface` objects, one for each of
the machine's interfaces, in the order the system lists them. The method is
not available on Windows, where it raises `SYNTAX 48.3`, as `localAddresses`
does.

r[oosockets.network.interface]
A `NetworkInterface` has the attributes `name`, the interface's name; `index`,
its number; `addresses`, an array of its addresses, IPv4 before IPv6 as the
system lists them, a link-local address with its interface as its zone; and
`up`, `loopback` and `multicast`, each `1` or `0`: whether the interface is up,
is a loopback interface, and can send multicast. Its `string` is its name. A
program does not make one: `interfaces` does.

```rexx
do i over .Network~interfaces
  if \i~loopback then iterate
  say (i~string == i~name) i~up i~index~dataType("W") (i~addresses~items > 0)
  leave
end
::requires "oosockets.cls"
```

```output
1 1 1 1
```

## The timeout of lookups

r[oosockets.network.lookuptimeout]
`lookupTimeout` returns the limit of every lookup that has no timeout of its
own, as it was set, or `.nil`, which it is to begin with and which sets no
limit.

r[oosockets.network.lookuptimeout.set]
`lookupTimeout=` sets it, to `.nil` or to a timeout as [the timeout
rule](r:oosockets.index.timeouts.argument) takes it, for every lookup the
interpreter begins from then on, in every activity.

```rexx
n = .Network
say n~lookupTimeout
n~lookupTimeout = " 2.50 "
say "["n~lookupTimeout"]"
n~lookupTimeout = .nil
say n~lookupTimeout
signal on syntax
n~lookupTimeout = "soon"
syntax: say condition("o")~code
::requires "oosockets.cls"
```

```output
The NIL object
[ 2.50 ]
The NIL object
88.917
```

r[oosockets.network.lookuptimeout.limits]
A lookup whose method has a timeout, or that a `connectTimeout` covers, is
limited by that; any other lookup is limited by `lookupTimeout`.

```rexx
call value "OOSOCKETS_TEST_LOOKUP_DELAY", 3000, "ENVIRONMENT"
.Network~lookupTimeout = 0.1
signal on syntax
say .Network~resolve("localhost")
syntax: say condition("o")~additional[2]
::requires "oosockets.cls"
```

```output
ETIMEDOUT
```

## Deviations

r[oosockets.network.deviation.222]
`resolve` raises `SYNTAX 88.908` for a host that is the null string, as every
method of the package does for an empty host. ooRexx looks the null string up
and raises `SYNTAX 48.3`, so that the example below prints `48.3` there
([Deviation 222](../deviations.md)).

```rexx
signal on syntax
say .Network~resolve("")
syntax: say condition("o")~code
::requires "oosockets.cls"
```

```output
88.908
```

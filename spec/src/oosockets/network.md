---
element: "Network"
kind: class
deviations: [222, 226]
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
the machine's interfaces, in the order the system lists them.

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

```output no-oracle
ETIMEDOUT
```

## Waiting on several sockets

r[oosockets.network.select]
`select(sockets [, timeout] [, mode])` waits until at least one of the sockets
is ready, and returns a new `Array` of those that are, in the order the
collection's `allItems` gives them; an empty one when the timeout (`.nil`, the
default, for as long as it takes) runs out first. The sockets are an `Array`
or any other collection, and may be of any of the package's classes, mixed
([the deviation rule](r:oosockets.network.deviation.226)). A socket that is
closed, also by another activity while `select` waits, is ready. A `HALT` ends
the wait at the caller.

r[oosockets.network.select.mode]
With mode `R`, the default, a connection is ready when a read would not wait:
data has come, or its stream has ended, failed or been closed; a server is
ready when a client waits for `accept`. With `L` a connection is ready only
when a whole line has come, or its stream has ended. With `W` a connection is
ready when it takes more data without waiting, and a server only once it is
closed. The mode is a word of which only the first letter counts, `R`, `L` or
`W` in either case: `Read`, `line` and `w` are modes.

r[oosockets.network.select.kept]
Before it first looks at the sockets, `select` sends what `bufferOutput` kept
on each connection, as much as goes without waiting, unless a write is under
way on it in another activity; the rest stays kept.

r[oosockets.network.select.others]
A connection on which a read is under way in another activity is not ready to
read, a connection with a write under way not ready to write, and a server
with an `accept` under way not ready, unless it is closed: what comes is that
call's. `select` does not wait for those calls to return, nor longer than its
timeout.

r[oosockets.network.select.arguments]
A `sockets` that is not a collection, or an item that is not a socket, raises
`SYNTAX 88.917`; a timeout that is not `.nil` or a number of seconds raises
`88.917` (`88.925` for a negative one), a mode that does not begin with `R`, `L` or `W`,
the null string and a mode with a leading blank included, `88.916`. `sockets` is required (`93.901`), and arguments past the mode raise
`93.902`.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
s = srv~accept
all = .array~of(srv, s)
say .Network~select(all, 0)~items
d = .TCPSocket~new("127.0.0.1", srv~localPort)
c~lineOut("hello")
r = .Network~select(all, 5)
say r~items (r[1] == srv) (r[2] == s)
say .Network~select(.list~of(c), 0, "w")~items .Network~select(.list~of(c), 0, "Writable")~items
call try '.Network~select(c)'
call try '.Network~select(.array~of(c, 42))'
call try '.Network~select(all, -1)'
call try '.Network~select(all, 0, "x")'
call try '.Network~select(all, 0, " r")'
c~close; d~close; s~close; srv~close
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
0
2 1 1
1 1
88.917
88.917
88.925
88.916
88.916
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

r[oosockets.network.deviation.226]
`select` takes the sockets of a collection from its `allItems`, the items of a
`Directory` or a `Stem` as well. ooRexx takes a `Directory`'s indexes and a
`Stem`'s tails there, and raises `SYNTAX 88.917` for the index below, so that
the example prints `88.917` ([Deviation 226](../deviations.md)).

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
signal on syntax
say .Network~select(.directory~of(("client", c)), 5, "W")~items
signal done
syntax: say condition("o")~code
done: c~close; srv~close
::requires "oosockets.cls"
```

```output
1
```

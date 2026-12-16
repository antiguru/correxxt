---
element: "TCPServerSocket"
kind: class
---

# TCPServerSocket

A `TCPServerSocket` of [the ooSockets package](index.md) listens on a port for
the connections of clients, and makes a [`TCPSocket`](tcpsocket.md) for each
one it accepts. The examples listen on a port the system chooses.

r[oosockets.tcpserversocket.new]
`new(port [, address] [, backlog])` listens on the port, 0 for one the system
chooses, and returns the server. Without an address, or with the null string,
it listens on every address of the machine, IPv6 and IPv4 alike; with an
address, on that one; with a name, on every address of the name, all on the
same port, and the system's choice of a port is one free on all of them. An
address of the name that is not the machine's, or of a family the machine
does not have, is left out, unless no address is left. Where it cannot listen
on one address, as when the port is in use there, it raises `SYNTAX 48.3` and
listens on none. `backlog` is how many connections may wait to be accepted,
0 or omitted for the system's largest; it must be a whole number not negative
(`SYNTAX 88.904`). The port is required (`93.901`), a port that is not a whole
number raises `SYNTAX 88.903` and one out of range `88.907`, and arguments past
the backlog raise `93.902`.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
say srv~localAddresses~makeString("L", " ") (srv~localPort > 0)
signal on syntax
other = .TCPServerSocket~new(srv~localPort, "127.0.0.1")
syntax:
say condition("o")~code condition("o")~additional[2]
srv~close
::requires "oosockets.cls"
```

```output
127.0.0.1 1
48.3 EADDRINUSE
```

r[oosockets.tcpserversocket.accept]
`accept` returns a `TCPSocket` for the next client's connection, waiting until
one comes. Calls of `accept` from several activities take the connections in
the order the calls came. Where `acceptTimeout` runs out first, it returns
`.nil`. A server that is closed, before the call or while it waits, raises
`SYNTAX 48.3`.

r[oosockets.tcpserversocket.accepttimeout]
`acceptTimeout` limits each `accept`'s wait, as [the timeout
rule](r:oosockets.index.timeouts.argument) has it; it returns the value as it
was set, `.nil` at first.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
say srv~acceptTimeout
srv~acceptTimeout = 0.2
say srv~accept
c = .TCPSocket~new("127.0.0.1", srv~localPort)
s = srv~accept
say s~class~id (s~remotePort = c~localPort)
s~close; c~close; srv~close
::requires "oosockets.cls"
```

```output
The NIL object
The NIL object
TCPSOCKET 1
```

r[oosockets.tcpserversocket.localaddress]
`localAddresses` returns a new array of the addresses the server listens on,
as [the addresses rule](r:oosockets.index.addresses.shown) shows them, `::` or
`0.0.0.0` for every address; `localAddress` returns the first, and `localPort`
the port. Once the server is closed, the array is empty, the address the null
string and the port 0.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
a = srv~localAddresses
say a~class~id a~items a[1] srv~localAddress (a \== srv~localAddresses)
srv~close
say srv~localAddresses~items "["srv~localAddress"]" srv~localPort
::requires "oosockets.cls"
```

```output
Array 1 127.0.0.1 127.0.0.1 1
0 [] 0
```

r[oosockets.tcpserversocket.string]
`string` returns `a TCPServerSocket on port`, a blank and the port, also once
the server is closed.

```rexx
srv = .TCPServerSocket~new(0)
port = srv~localPort
say (wordpos(srv~localAddress, ":: 0.0.0.0") > 0) (srv~string = "a TCPServerSocket on port" port)
srv~close
say "["srv~localAddress"]" srv~localPort srv~localAddresses~items
say srv~string = "a TCPServerSocket on port" port
::requires "oosockets.cls"
```

```output
1 1
[] 0 0
1
```

r[oosockets.tcpserversocket.readable]
`readable([timeout])` returns `.true` when a client's connection waits to be
accepted, so that `accept` would not wait, and `.false` when the timeout runs
out first; a closed server is ready.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
say srv~readable(0.1)
c = .TCPSocket~new("127.0.0.1", srv~localPort)
say srv~readable
s = srv~accept
srv~close
say srv~readable(0)
s~close; c~close
::requires "oosockets.cls"
```

```output
0
1
1
```

r[oosockets.tcpserversocket.close]
`close` stops listening and returns `READY:`; an `accept` that waits in
another activity ends with `SYNTAX 48.3`. Closing a closed server does
nothing.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
say srv~readable(0)
c = .TCPSocket~new("127.0.0.1", srv~localPort)
say srv~readable(5)
say srv~close srv~close
signal on syntax
srv~accept
syntax:
say condition("o")~code
c~close
::requires "oosockets.cls"
```

```output
0
1
READY: READY:
48.3
```

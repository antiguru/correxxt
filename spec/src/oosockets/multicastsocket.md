---
element: "MulticastSocket"
kind: class
---

# MulticastSocket

A `MulticastSocket` of [the ooSockets package](index.md) is a
[`UDPSocket`](udpsocket.md) that joins multicast groups, whose port other
sockets may share, and that chooses how far its datagrams to a group go, from
which interface they leave, and whether they come back to this machine. A
group is an IPv4 address from `224.0.0.0` to `239.255.255.255` or an IPv6
address that begins with `ff`. Sending to a group needs no membership. Every
method of a `UDPSocket` is a `MulticastSocket`'s too, and `string` returns `a
MulticastSocket on port`, a blank and the port.

An interface is one of the machine's network interfaces, given by its name,
its index, or one of its addresses; [`NetworkInterface`](network.md) lists
them.

r[oosockets.multicastsocket.new]
`new([port] [, address])` makes the socket as [`UDPSocket~new`](r:oosockets.udpsocket.new)
does. A socket that receives a group's datagrams is made on the port they are
sent to and without an address; one made with an address or a name sends to
groups from that address, and most systems give it only the datagrams sent to
that address.

```rexx
m = .MulticastSocket~new(0)
say m~class~id (wordpos(m~localAddress, ":: 0.0.0.0") > 0),
  (m~string = "a MulticastSocket on port" m~localPort)
say m~isA(.UDPSocket)
m~close
::requires "oosockets.cls"
```

```output
MULTICASTSOCKET 1 1
1
```

r[oosockets.multicastsocket.shared]
Other `MulticastSocket`s may be made on a `MulticastSocket`'s port: each
receives the datagrams of the groups it joined, and a datagram sent to the
port alone, not to a group, reaches one of them. The options `SO_REUSEADDR`
and, where the system has it, `SO_REUSEPORT` are 1.

```rexx
a = .MulticastSocket~new(0, "127.0.0.1")
b = .MulticastSocket~new(a~localPort, "127.0.0.1")
say (a~localPort = b~localPort) a~option("SO_REUSEADDR")
a~close; b~close
::requires "oosockets.cls"
```

```output
1 1
```

r[oosockets.multicastsocket.joingroup]
`joinGroup(group [, interface])` makes the socket a member of the group, an
address or a name: from then on, `receive` returns the datagrams sent to the
group too. Without an interface, or with the null string, the system chooses
it. An address that is not a group's raises `SYNTAX 48.3`, as do an interface
that is not the machine's and a group the socket has joined on that interface
already. A null string for the group raises `SYNTAX 88.908`, and an argument
past the interface `93.902`. On a socket made with a name that has several
addresses, the group is joined on every address of the group's family, or on
none.

```rexx
m = .MulticastSocket~new(0)
m~joinGroup("239.255.42.1", "127.0.0.1")
signal on syntax
m~joinGroup("10.0.0.1")
syntax:
say condition("o")~code condition("o")~additional[2]
m~close
::requires "oosockets.cls"
```

```output
48.3 EINVAL
```

r[oosockets.multicastsocket.leavegroup]
`leaveGroup(group [, interface])` ends the membership that `joinGroup` with the
same arguments began. Leaving a group the socket is not a member of raises
`SYNTAX 48.3`.

```rexx
m = .MulticastSocket~new(0)
m~joinGroup("239.255.42.2", "127.0.0.1")
m~leaveGroup("239.255.42.2", "127.0.0.1")
signal on syntax
m~leaveGroup("239.255.42.2", "127.0.0.1")
syntax:
say condition("o")~code
m~close
::requires "oosockets.cls"
```

```output
48.3
```

r[oosockets.multicastsocket.joined]
A `receive` returns no datagram sent to a group the socket has not joined,
though another socket on its port has, and `peek`, `available`, `readable`
and `select` do not see one.

r[oosockets.multicastsocket.interface]
An interface given by an address is the interface that has the address, and
one given by its name the interface of that name; one that is not the
machine's raises `SYNTAX 48.3`. An index is given to the system as it is, and
the system refuses one no interface has.

r[oosockets.multicastsocket.timetolive]
`timeToLive` returns how many routers a datagram the socket sends to a group
may pass, 1 at first: 1 keeps it in the local network, 0 in this machine.
Setting it takes a whole number (`SYNTAX 88.903`) from 0 to 255 (`88.907`),
the time to live of IPv4 and the hop limit of IPv6 alike.

```rexx
m = .MulticastSocket~new(0)
say m~timeToLive
m~timeToLive = 0
say m~timeToLive
signal on syntax
m~timeToLive = 256
syntax:
say condition("o")~code
m~close
::requires "oosockets.cls"
```

```output
1
0
88.907
```

r[oosockets.multicastsocket.loopback]
`loopback` returns `.true`, the default, where the datagrams the socket sends
to a group reach the group's members on this machine too, and `.false`
otherwise; setting it takes `.true` or `.false` (`SYNTAX 88.927`).

```rexx
m = .MulticastSocket~new(0)
say m~loopback
m~loopback = .false
say m~loopback
m~close
::requires "oosockets.cls"
```

```output
1
0
```

r[oosockets.multicastsocket.networkinterface]
`networkInterface` returns the interface the datagrams the socket sends to a
group leave from, as it was set, and the null string, the default, where the
system chooses. Setting it takes an interface or the null string.

```rexx
m = .MulticastSocket~new(0)
say "["m~networkInterface"]"
m~networkInterface = "127.0.0.1"
say m~networkInterface
m~close
::requires "oosockets.cls"
```

```output
[]
127.0.0.1
```

r[oosockets.multicastsocket.closed]
Of a closed `MulticastSocket`, `timeToLive`, `loopback` and `networkInterface`
return their last values; setting one, `joinGroup` and `leaveGroup` raise
`SYNTAX 48.3` as [the close rule](r:oosockets.udpsocket.close) has it.

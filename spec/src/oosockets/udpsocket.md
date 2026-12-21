---
element: "UDPSocket"
kind: class
deviations: [223, 233, 234, 254]
---

# UDPSocket

A `UDPSocket` of [the ooSockets package](index.md) sends and receives
datagrams: each `send` sends one, which arrives whole or not at all, and each
`receive` answers the next one as a [`Datagram`](datagram.md), with the
address and the port it came from. Nothing tells the sender whether a datagram
arrived, and datagrams may arrive in another order than they were sent. Every
failure raises `SYNTAX 48.3` ([the error rules](r:oosockets.index.errors.codes));
a `UDPSocket` raises no `NOTREADY`. The examples use sockets on the loopback
address and ports the system chooses.

r[oosockets.udpsocket.new]
`new([port] [, address])` makes a socket on the port, omitted or 0 for one the
system chooses, and returns it. Without an address, or with the null string,
the socket is on every address of the machine, IPv6 and IPv4 alike; with an
address, on that one, `0.0.0.0` being every address of IPv4 and `::` every
address of IPv6 alone; with a name, on every address of the name, all on the
same port, as [`TCPServerSocket~new`](r:oosockets.tcpserversocket.new) has it:
an address of the name that is not the machine's, or of a family the machine
does not have, is left out unless no address is left, and where one address
cannot be used, as when another socket has the port there, it raises
`SYNTAX 48.3` and makes no socket. A port that is not a whole number raises
`SYNTAX 88.903`, one out of range `88.907`, and an argument past the address
`93.902`.

```rexx
u = .UDPSocket~new(0, "127.0.0.1")
say u~localAddress (u~localPort > 0)
signal on syntax
v = .UDPSocket~new(u~localPort, "127.0.0.1")
syntax:
say condition("o")~code condition("o")~additional[2]
u~close
::requires "oosockets.cls"
```

```output
127.0.0.1 1
48.3 EADDRINUSE
```

```rexx
u = .UDPSocket~new(0, "0.0.0.0")
c = .UDPSocket~new(0, "127.0.0.1")
c~send("x", "127.0.0.1", u~localPort)
d = u~receive
say u~localAddress d~localAddress d~address
u~close; c~close
::requires "oosockets.cls"
```

```output
0.0.0.0 127.0.0.1 127.0.0.1
```

r[oosockets.udpsocket.several]
A socket made with a name that has several addresses behaves as one socket:
`receive`, `peek`, `available`, `readable` and `select` look at every address
it is on, and whatever is set on it, a buffer size, `broadcast` or an option,
is set on every address.

r[oosockets.udpsocket.send]
`send(data, host, port)` sends the data as one datagram to the host, a name or
an address, and the port, a number or a service's name, and returns nothing.
Host and port are required on a socket that is not connected (`SYNTAX
93.901`, and a null string for either `88.908`); a port out of range raises
`88.907`. A port 0, a host or a service that is not found, a destination of a
family the socket does not have, and data longer than a datagram can hold
(65,507 bytes over IPv4, 65,527 over IPv6) raise `SYNTAX 48.3`. Where the
system has no room for the datagram yet, `send` waits for it as [the waits
rules](r:oosockets.index.timeouts.activities) have it.

```rexx
a = .UDPSocket~new(0, "127.0.0.1")
b = .UDPSocket~new(0, "127.0.0.1")
a~send("hello", "127.0.0.1", b~localPort)
d = b~receive
say d (d~port = a~localPort) d~address
signal on syntax
a~send("x", "127.0.0.1", 0)
syntax:
say condition("o")~code condition("o")~additional[2]
a~close; b~close
::requires "oosockets.cls"
```

```output
hello 1 127.0.0.1
48.3 EINVAL
```

r[oosockets.udpsocket.send.name]
A host name is looked up at every `send`, and the answer to a name, a failure
as well, is used again for the sends within a second of it. Of a name with IPv4
and IPv6 addresses, the datagram goes to the first IPv4 address where the
socket takes IPv4, and to the first IPv6 one otherwise: nothing answers a
datagram, so no other address is tried.

```rexx
a = .UDPSocket~new
b = .UDPSocket~new(0, "127.0.0.1")
a~send("by name", "localhost", b~localPort)
say b~receive
a~close; b~close
::requires "oosockets.cls"
```

```output
by name
```

r[oosockets.udpsocket.send.from]
A datagram sent to one of the last 1,024 senders of datagrams to the socket
leaves from the machine's address that sender's last datagram came to, so
that an answer comes from where the question was sent. That holds as well on
a socket made with `0.0.0.0` or `::`, whose `Datagram`s still give that
address as [their `localAddress`](r:oosockets.datagram.localaddress). Where
that datagram came to a group's or a broadcast address, or the system will
not send from the address, the system chooses the address the answer leaves
from, and the answer is sent all the same ([the deviation
rule](r:oosockets.udpsocket.deviation.233) for `0.0.0.0` and `::`). A
datagram to anyone else leaves
from the socket's address of the destination's family on a socket made with
an address or a name, and from the address the system chooses on a socket on
every address, made without an address or with `0.0.0.0` or `::`. On a system
that does not tell where a datagram was sent to, the system chooses for a
socket on every address.

r[oosockets.udpsocket.receive]
`receive` waits for the next datagram and returns it as a
[`Datagram`](datagram.md); where `receiveTimeout` runs out first, it returns
`.nil`, which means nothing else. A socket that is closed, before the call or
while it waits, raises `SYNTAX 48.3`. Where receives wait in several
activities at once, which of them takes the next datagram is not specified.

```rexx
a = .UDPSocket~new(0, "127.0.0.1")
b = .UDPSocket~new(0, "127.0.0.1")
b~receiveTimeout = 0.1
say b~receive
a~send("one", "127.0.0.1", b~localPort)
a~send("two", "127.0.0.1", b~localPort)
say b~receive b~receive
a~close; b~close
::requires "oosockets.cls"
```

```output
The NIL object
one two
```

r[oosockets.udpsocket.receive.whole]
A datagram is never cut short: `receive` returns every byte of it, up to the
largest datagram there is, and an empty datagram as a `Datagram` whose data is
the null string.

```rexx
a = .UDPSocket~new(0, "127.0.0.1")
b = .UDPSocket~new(0, "127.0.0.1")
a~send(copies("x", 60000), "127.0.0.1", b~localPort)
a~send("", "127.0.0.1", b~localPort)
say length(b~receive~data) "[" || b~receive || "]"
a~close; b~close
::requires "oosockets.cls"
```

```output
60000 []
```

r[oosockets.udpsocket.receive.order]
On a socket made with a name that has several addresses, the next datagram is
one that waits on any of them, looking first at the address after the one the
last datagram came to, so that a busy address keeps no other waiting.

r[oosockets.udpsocket.receivetimeout]
`receiveTimeout` limits each `receive` and `peek`'s wait, as [the timeout
rule](r:oosockets.index.timeouts.argument) has it; it returns the value as it
was set, `.nil` at first. A value that is neither `.nil` nor a number raises
`SYNTAX 88.917`, and a negative one `88.925`.

```rexx
u = .UDPSocket~new(0, "127.0.0.1")
say u~receiveTimeout
u~receiveTimeout = 0.25
say u~receiveTimeout
signal on syntax
u~receiveTimeout = -1
syntax:
say condition("o")~code
u~close
::requires "oosockets.cls"
```

```output
The NIL object
0.25
88.925
```

r[oosockets.udpsocket.sendtimeout]
`sendTimeout` limits each `send`'s wait for room in the system's buffer for what
is sent, as [the timeout rule](r:oosockets.index.timeouts.argument) has it; it
returns the value as it was set, `.nil` at first, and is the option
`SO_SNDTIMEO` in milliseconds to the nearest, `0` for none. A value that is
neither `.nil` nor a number raises `SYNTAX 88.917`, and a negative one `88.925`.
The setting and the option are kept once the socket is closed. A send waits
only while the buffer is full; where the time, counted from the moment it found
no room, is over, the datagram is not sent and the send raises `SYNTAX 48.3` with
`timed out` and the host and the port, and the error name `ETIMEDOUT`. A
`sendTimeout` of 0 gives up at once, without waiting. The limit applies to a
connected socket's `send` as well.

```rexx
u = .UDPSocket~new(0, "127.0.0.1")
say u~sendTimeout u~option("SO_SNDTIMEO")
u~sendTimeout = 0.4
say u~sendTimeout u~option("SO_SNDTIMEO")
u~sendTimeout = 0.0005
say u~sendTimeout u~option("SO_SNDTIMEO")
call try 'u~sendTimeout = -1'
call try 'u~sendTimeout = "soon"'
call try 'u~option("SO_SNDTIMEO", 100)'
u~send("x", "127.0.0.1", u~localPort)
say u~receive~data
u~sendTimeout = .nil
say u~sendTimeout u~option("SO_SNDTIMEO")
u~sendTimeout = 3
u~close
say u~sendTimeout u~option("SO_SNDTIMEO")
exit
try:
  signal on syntax name bad
  interpret arg(1)
  return
bad:
  say condition("o")~code
  return
::requires "oosockets.cls"
```

```output
The NIL object 0
0.4 400
0.0005 1
88.925
88.917
88.937
x
The NIL object 0
3 3000
```

r[oosockets.udpsocket.peek]
`peek` waits as `receive` does and returns the same `Datagram` the next
`receive` returns, without taking it: the next `receive` or `peek` returns that
datagram again. Where the system reported an error that `receive` would raise,
`peek` raises it and leaves it: the next `receive` or `peek` raises it again
([the deviation rule](r:oosockets.udpsocket.deviation.234)). An error left so is
the peer's: `connect` and `disconnect` drop it.

```rexx
a = .UDPSocket~new(0, "127.0.0.1")
b = .UDPSocket~new(0, "127.0.0.1")
a~send("abc", "127.0.0.1", b~localPort)
say b~peek b~peek b~receive
b~receiveTimeout = 0.1
say b~peek
a~close; b~close
::requires "oosockets.cls"
```

```output
abc abc abc
The NIL object
```

```rexx
p = .UDPSocket~new(0, "127.0.0.1")
port = p~localPort
p~close
u = .UDPSocket~new(0, "127.0.0.1")
u~connect("127.0.0.1", port)
u~send("x")
call SysSleep 0.2
u~receiveTimeout = 0.3
do
  say u~peek
catch c = syntax
  say c~code c~additional[2] u~readable(0)
end
u~connect("127.0.0.1", port)
say u~readable(0) u~receive
u~close
::requires "oosockets.cls"
```

```output
48.3 ECONNREFUSED 1
0 The NIL object
```

r[oosockets.udpsocket.peek.activities]
A datagram that `peek`, `available`, `readable` or `select` found, or an
error, is the next `receive`'s in every activity: a `receive`, `peek`,
`readable` or `select` that waits in another activity returns at once, as it
would had the datagram just arrived.

r[oosockets.udpsocket.available]
`available` returns the size in bytes of the datagram the next `receive`
would return now without waiting, and 0 where none waits, where the socket is
closed, and while a `receive` waits in another activity, whose datagram the
next one is. It never waits, and the datagram stays. An empty datagram is 0
as well; `readable` tells it from none.

```rexx
a = .UDPSocket~new(0, "127.0.0.1")
b = .UDPSocket~new(0, "127.0.0.1")
say b~available
a~send("abc", "127.0.0.1", b~localPort)
say b~readable(1) b~available
d = b~receive
say b~available
b~close
say b~available
a~close
::requires "oosockets.cls"
```

```output
0
1 3
0
0
```

r[oosockets.udpsocket.readable]
`readable([timeout] [, mode])` is [`select`](r:oosockets.network.select) of
this socket alone. The `mode` argument goes beyond the ooSockets book, which
gives a `UDPSocket`'s `readable` only the timeout; it is a `TCPSocket`'s
`readable`'s, and ooRexx takes it too. In mode `R` it returns `.true` when a datagram waits, or the
system reported an error a `receive` would raise, so that `receive` returns
at once, and `.false` where the timeout runs out first. A closed socket is
ready. While a `receive` waits in another activity, the socket is not ready
for this one. In mode `W` it is ready where a datagram can be sent without
waiting.

```rexx
a = .UDPSocket~new(0, "127.0.0.1")
b = .UDPSocket~new(0, "127.0.0.1")
say b~readable(0.1) b~readable(0, "W")
a~send("x", "127.0.0.1", b~localPort)
say b~readable
b~close
say b~readable(0)
a~close
::requires "oosockets.cls"
```

```output
0 1
1
1
```

r[oosockets.udpsocket.connect]
`connect(host, port)` makes the host and port the socket's peer: from then
on `send(data)` sends to it, `receive` returns only what the peer sends, and
`connected` returns `.true`; `remoteAddress` returns the peer's address and
`remotePort` its port. A connected socket may be connected to another peer.
Where the peer has nothing on its port, the system may say so, and the next
`receive` or `send` raises `SYNTAX 48.3`; a socket that is not connected is
never told. A host and a port given to `send` on a connected socket raise
`SYNTAX 88.938`. A connect that the system makes to the socket's own address
and port is undone: it raises `SYNTAX 48.3` with `ECONNREFUSED`, as a refusal
does, and the socket is not connected afterwards, also when it had a peer
before ([the deviation rule](r:oosockets.udpsocket.deviation.254)).

```rexx
a = .UDPSocket~new(0, "127.0.0.1")
b = .UDPSocket~new(0, "127.0.0.1")
a~connect("127.0.0.1", b~localPort)
say a~connected a~remoteAddress (a~remotePort = b~localPort)
a~send("to the peer")
say b~receive
signal on syntax
a~send("x", "127.0.0.1", b~localPort)
syntax:
say condition("o")~code
a~close; b~close
::requires "oosockets.cls"
```

```output
1 127.0.0.1 1
to the peer
88.938
```

```rexx
a = .UDPSocket~new(0, "127.0.0.1")
signal on syntax
a~connect("127.0.0.1", a~localPort)
syntax:
say condition("o")~code condition("o")~additional[2] a~connected
a~close
::requires "oosockets.cls"
```

```output
48.3 ECONNREFUSED 0
```

r[oosockets.udpsocket.connect.name]
A host name is looked up as [the send rule](r:oosockets.udpsocket.send.name)
has it. A socket made with a name that has several addresses reaches the peer
from its first address of the peer's family, and receives on that address
alone until `disconnect`.

r[oosockets.udpsocket.disconnect]
`disconnect` undoes `connect`: `send` takes a host and a port again, `receive`
returns the datagrams of any sender, `connected` returns `.false`,
`remoteAddress` the null string and `remotePort` 0. The socket keeps its port,
and its address where the system keeps it. A socket that is not connected, or
closed, is left as it is.

```rexx
a = .UDPSocket~new(0, "127.0.0.1")
port = a~localPort
a~connect("127.0.0.1", 9)
a~disconnect
say a~connected "["a~remoteAddress"]" a~remotePort (a~localPort = port)
a~disconnect
a~close
::requires "oosockets.cls"
```

```output
0 [] 0 1
```

r[oosockets.udpsocket.disconnect.freebsd]
On FreeBSD, where a UDP socket that is disconnected receives nothing again,
`disconnect` raises `SYNTAX 48.3` and the socket stays connected.

r[oosockets.udpsocket.localaddress]
`localAddresses` returns a new array of the addresses the socket is on, `::`
or `0.0.0.0` for every address, in the order the name's lookup gave them;
`localAddress` returns the first, and, while the socket is connected, the
address the peer is reached from; `localPort` returns the port. Once the
socket is closed, the array is empty, the address the null string and the
port 0.

```rexx
u = .UDPSocket~new(0)
say (wordpos(u~localAddress, ":: 0.0.0.0") > 0) u~localAddresses~items
u~connect("127.0.0.1", 9)
say u~localAddress
u~close
say "["u~localAddress"]" u~localPort u~localAddresses~items
::requires "oosockets.cls"
```

```output
1 1
127.0.0.1
[] 0 0
```

r[oosockets.udpsocket.string]
`string` returns `a UDPSocket on port`, a blank and the port, also once the
socket is closed.

```rexx
u = .UDPSocket~new(0, "127.0.0.1")
s = u~string
say s = "a UDPSocket on port" u~localPort
u~close
say u~string = s
::requires "oosockets.cls"
```

```output
1
1
```

r[oosockets.udpsocket.broadcast]
`broadcast` returns `.true` where the socket may send to a broadcast address
and `.false`, the default, otherwise; setting it takes `.true` or `.false`
(`SYNTAX 88.927`). It is the option `SO_BROADCAST`. A closed socket returns
`.false`, and setting it there raises `SYNTAX 48.3`.

```rexx
u = .UDPSocket~new(0, "127.0.0.1")
say u~broadcast
u~broadcast = .true
say u~broadcast u~option("SO_BROADCAST")
u~close
say u~broadcast
::requires "oosockets.cls"
```

```output
0
1 1
0
```

r[oosockets.udpsocket.buffers]
`receiveBufferSize` and `sendBufferSize` are the options `SO_RCVBUF` and
`SO_SNDBUF`, as [the buffers rule](r:oosockets.options.buffers) has them. A new
socket's buffers hold at least 131,072 bytes where the system allows that.

```rexx
u = .UDPSocket~new(0, "127.0.0.1")
say u~receiveBufferSize >= 131072
u~close
say u~receiveBufferSize u~sendBufferSize
::requires "oosockets.cls"
```

```output
1
0 0
```

r[oosockets.udpsocket.options]
`option`, `options` and the class method `options` are [the socket
options](options.md) of the socket, as [the datagram
rule](r:oosockets.options.datagram) has them.

r[oosockets.udpsocket.close]
`close` closes the socket and returns `READY:`; a `receive` or `peek` that
waits in another activity ends with `SYNTAX 48.3`, whose first item of
`ADDITIONAL` is `the UDP socket is closed` and the port in parentheses, and so
does any later use of the socket but the methods that report on it. Closing a
closed socket does nothing.

```rexx
u = .UDPSocket~new(0, "127.0.0.1")
port = u~localPort
m = .Receiver~new~start("receive", u)
call SysSleep 0.3
say u~close
say m~result = "48.3 the UDP socket is closed (port" port")"
say u~close
::class Receiver
::method receive
  use arg u
  do
    u~receive
  catch c = syntax
    return c~code c~additional[1]
  end
  return "received"
::requires "oosockets.cls"
```

```output
READY:
1
READY:
```

## Deviations

r[oosockets.udpsocket.deviation.223]
A method of the package that takes no arguments raises `SYNTAX 93.902` when
given one, as [the TCPSocket rule](r:oosockets.tcpsocket.deviation.223) has
it. ooRexx ignores the argument for many of a `UDPSocket`'s, so that the
example below prints `0` there (Deviation 223).

```rexx
u = .UDPSocket~new(0, "127.0.0.1")
signal on syntax
say u~available(1)
syntax: say condition("o")~code
u~close
::requires "oosockets.cls"
```

```output
93.902
```

r[oosockets.udpsocket.deviation.254]
A socket with a peer that is connected to its own address and port has no
peer afterwards: `connected` returns `.false`, and a `send` without a host and
port is a send on a socket that is not connected. ooRexx keeps `connected` at
`.true` there, while the system has dropped the old peer, so that the example
below prints `1` there and its next `send` raises `SYNTAX 48.3`
(Deviation 254).

```rexx
a = .UDPSocket~new(0, "127.0.0.1")
b = .UDPSocket~new(0, "127.0.0.1")
a~connect("127.0.0.1", b~localPort)
signal on syntax
a~connect("127.0.0.1", a~localPort)
syntax:
say condition("o")~code condition("o")~additional[2]
say a~connected
a~close; b~close
::requires "oosockets.cls"
```

```output
48.3 ECONNREFUSED
0
```

r[oosockets.udpsocket.deviation.233]
A socket made with `0.0.0.0` or `::` answers a sender from the machine's
address the sender's datagram came to, as a socket made without an address
does. ooRexx answers from the address the system chooses, so that on Linux,
where every `127.x.y.z` address is the machine's, the client below, connected
to `127.0.0.2`, receives nothing and the example prints `0.0.0.0 The NIL
object` there (Deviation 233).

```rexx
srv = .UDPSocket~new(0, "0.0.0.0")
c = .UDPSocket~new(0, "127.0.0.1")
c~connect("127.0.0.2", srv~localPort)
c~send("question")
d = srv~receive
srv~send("answer", d~address, d~port)
c~receiveTimeout = 1
say d~localAddress c~receive
srv~close; c~close
::requires "oosockets.cls"
```

```output
127.0.0.2 answer
```

r[oosockets.udpsocket.deviation.234]
A `peek` that raises an error the system reported leaves it for the next
`receive`, which raises it again. ooRexx's `peek` uses the error up, so that
in the example below, where the peer has nothing on its port, the `receive`
after the `peek` waits out its timeout and returns `.nil` there
(Deviation 234).

```rexx
p = .UDPSocket~new(0, "127.0.0.1")
port = p~localPort
p~close
u = .UDPSocket~new(0, "127.0.0.1")
u~connect("127.0.0.1", port)
u~send("x")
call SysSleep 0.2
u~receiveTimeout = 0.5
do i = 1 to 2
  do
    if i = 1 then say u~peek
    else say u~receive
  catch c = syntax
    say c~code c~additional[2]
  end
end
u~close
::requires "oosockets.cls"
```

```output
48.3 ECONNREFUSED
48.3 ECONNREFUSED
```

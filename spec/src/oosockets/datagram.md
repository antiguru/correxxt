---
element: "Datagram"
kind: class
---

# Datagram

A `Datagram` of [the ooSockets package](index.md) is what a
[`UDPSocket`](udpsocket.md)'s `receive` or `peek` returns: the data of one
datagram, the address and the port of its sender, and the address it was sent
to.

r[oosockets.datagram.attributes]
`data` returns the bytes received, `address` the sender's address, as [the
addresses rule](r:oosockets.index.addresses.shown) shows it, and `port` the
sender's port. They cannot be set (`SYNTAX 97.1`).

```rexx
a = .UDPSocket~new(0, "127.0.0.1")
b = .UDPSocket~new(0, "127.0.0.1")
a~send("ping", "127.0.0.1", b~localPort)
d = b~receive
say d~class~id d~data d~address (d~port = a~localPort)
signal on syntax
d~data = "pong"
syntax:
say condition("o")~code
a~close; b~close
::requires "oosockets.cls"
```

```output
DATAGRAM ping 127.0.0.1 1
97.1
```

r[oosockets.datagram.localaddress]
`localAddress` returns the address the datagram was sent to: of a socket made
with an address, that address; of one made with a name that has several
addresses, the one of them the datagram came to; of one made without an
address, or with `0.0.0.0` or `::`, the machine's address it was sent to, and a group's address for a
datagram sent to a group, as the system tells it, or `::` or `0.0.0.0`, the
socket's own address, on a system that does not.

```rexx
a = .UDPSocket~new(0, "127.0.0.1")
b = .UDPSocket~new(0)
a~send("x", "127.0.0.1", b~localPort)
say b~receive~localAddress
a~close; b~close
::requires "oosockets.cls"
```

```output
127.0.0.1
```

r[oosockets.datagram.string]
`string` and `makeString` return the data, so that a `Datagram` stands for its
data where a string is wanted.

```rexx
a = .UDPSocket~new(0, "127.0.0.1")
b = .UDPSocket~new(0, "127.0.0.1")
a~send("hello", "127.0.0.1", b~localPort)
d = b~receive
say d d~makeString ("say:" d)
a~close; b~close
::requires "oosockets.cls"
```

```output
hello hello say: hello
```

r[oosockets.datagram.new]
`new(data, address, port [, localAddress])` returns a new `Datagram` with
these values, as they are given and not checked; `localAddress` is the null
string where it is omitted. Fewer than three arguments raise `SYNTAX 93.901`,
more than four `93.902`.

```rexx
d = .Datagram~new("abc", "192.0.2.1", "0005")
say d~data d~address d~port "["d~localAddress"]"
signal on syntax
d = .Datagram~new("abc", "192.0.2.1")
syntax:
say condition("o")~code
::requires "oosockets.cls"
```

```output
abc 192.0.2.1 0005 []
93.901
```

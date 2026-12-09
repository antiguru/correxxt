---
element: "StreamSocket"
kind: class
---

# StreamSocket

A `StreamSocket` is an `InputOutputStream` over a stream socket of [the rxsock
library](index.md): a program reads and writes it with the methods of a stream,
and the bytes go over the connection. The class is not preloaded. A program
makes it available with `::requires "streamsocket.cls"`, which also makes the
`Socket` and `InetAddress` classes of `socket.cls` available, and both files
are part of every installation. This page states how a `StreamSocket` is made.
What its stream methods do once it is made is not specified yet.

## Making a stream

r[rxsock.streamsocket.new]
`new` takes either one argument, a `Socket`, or a host, a port and an optional
buffer size. Made from a `Socket` that is connected, the stream is open on that
connection: its `state` is `READY` and what it writes goes to the peer. Made
from a host and a port, the stream makes a socket of its own that is not
connected yet, though its `state` is already `READY`; `open` connects that
socket to the host and port and answers `READY:`.
Made from a `Socket` that has no peer, `new` raises `SYNTAX 97.1`, and made from
one argument that is not a `Socket`, it raises `SYNTAX 93.914`.

```rexx
srv = .Socket~new
say srv~bind(.InetAddress~new('127.0.0.1', 0)) srv~listen(5)
port = srv~getSockName~port
cli = .Socket~new
say cli~connect(.InetAddress~new('127.0.0.1', port))
conn = srv~accept
s = .StreamSocket~new(cli)
say s~class~id s~state
say s~lineOut('hello')
say conn~recv(100)~left(5)
t = .StreamSocket~new('127.0.0.1', port)
say t~state t~open
other = srv~accept
say (other \== .nil)
call close s, t, conn, other, srv
call make .Socket~new
call make 'not a socket'
exit
make: procedure
  signal on syntax
  s = .StreamSocket~new(arg(1))
  say 'made'
  return
syntax: say condition('o')~code
  return
close: procedure
  do i = 1 to arg()
    arg(i)~close
  end
  return
::requires "streamsocket.cls"
```

```output
0 0
0
StreamSocket READY
0
hello
READY READY:
1
97.1
93.914
```

---
element: "SockSocket"
kind: chapter
syntax: "SockSocket(domain, type, protocol); SockClose(socket); SockSoClose(socket); SockShutDown(socket, how); SockBind(socket, address); SockListen(socket, backlog); SockConnect(socket, address); SockAccept(socket [, address]); SockGetSockName(socket, address); SockGetPeerName(socket, address); SockSend(socket, data [, flags]); SockSendTo(socket, data [, flags], address); SockRecv(socket, variable, length [, flags]); SockRecvFrom(socket, variable, length [, flags], address); SockGetSockOpt(socket, level, option, variable); SockSetSockOpt(socket, level, option, value); SockIoctl(socket, command, value); SockSelect(read, write, except [, timeout]); SockGetHostByName(name, host); SockGetHostByAddr(address, host); SockGetHostName(); SockGetHostId()"
rexxref: "Rexx Socket Functions Library (rxsock) > Functions"
deviations: [204, 217, 258, 293, 313]
---

# Sockets

The functions on this page make a socket, give it an address, connect it,
send and receive, and ask and set its options. What every function of [the
rxsock library](index.md) shares holds here too: [the availability
rule](r:rxsock.index.available), [the argument rule](r:rxsock.index.args) and
[the error rule](r:rxsock.index.errors). A socket is named by its number, a
whole number that the system gives it and that depends on the run, so that an
example shows only that it is above `2`, which is the highest number of the
standard streams.

## Making and closing a socket

r[rxsock.sockets.socket]
`SockSocket(domain, type, protocol)` makes a socket and answers its number, or `-1`.
`domain` is `AF_INET`. `type` is `SOCK_STREAM` for a connection to one peer that
carries a stream of bytes, `SOCK_DGRAM` for single messages, or `SOCK_RAW`, which asks
for a privilege. `protocol` is `0` for the usual protocol of the type,
`IPPROTO_TCP` or `IPPROTO_UDP`. Each is read in either case. A name that is none
of these raises `SYNTAX 40.1`. A socket is made open, in blocking mode, and
bound to no address, so that [its address](r:rxsock.sockets.address) is `0.0.0.0` with
the port `0`.

```rexx
a = SockSocket('AF_INET', 'SOCK_STREAM', 0)
b = SockSocket('af_inet', 'sock_dgram', 'ipproto_udp')
c = SockSocket('AF_INET', 'SOCK_STREAM', 'IPPROTO_TCP')
d = SockSocket('AF_INET', 'SOCK_DGRAM', 0)
say (a > 2) (b > 2) (c > 2) (d > 2) (a <> b) (b <> c) (c <> d) (a <> d)
say SockGetSockName(a, 'n.') n.family n.addr n.port
say SockClose(a) SockClose(b) SockClose(c) SockClose(d)
call try "SockSocket('AF_UNIX', 'SOCK_STREAM', 0)"
call try "SockSocket('AF_INET6', 'SOCK_STREAM', 0)"
call try "SockSocket('AF_INET', 'SOCK_X', 0)"
call try "SockSocket('AF_INET', 'SOCK_STREAM', 'x')"
call try "SockSocket('AF_INET', 'SOCK_STREAM', 6)"
call try "SockSocket('', 'SOCK_STREAM', 0)"
exit
try:
  signal on syntax name e
  interpret 'say arg(1) ''=>'' ' arg(1)
  return
e: say arg(1) '->' condition('o')~code
  return
::requires 'rxsock' library
```

```output
1 1 1 1 1 1 1 1
0 2 0.0.0.0 0
0 0 0 0
SockSocket('AF_UNIX', 'SOCK_STREAM', 0) -> 40.1
SockSocket('AF_INET6', 'SOCK_STREAM', 0) -> 40.1
SockSocket('AF_INET', 'SOCK_X', 0) -> 40.1
SockSocket('AF_INET', 'SOCK_STREAM', 'x') -> 40.1
SockSocket('AF_INET', 'SOCK_STREAM', 6) -> 40.1
SockSocket('', 'SOCK_STREAM', 0) -> 40.1
```

r[rxsock.sockets.inherit.deviation.313]
On a Unix-like system, a socket that `SockSocket` makes or `SockAccept`
answers is closed in every command that the program runs, so that no command
can read from it, write to it or accept on it. ooRexx r14436 leaves both open
in the command (Deviation 313).

```rexx
srv = SockSocket('AF_INET', 'SOCK_STREAM', 0)
a.family = 'AF_INET'; a.port = 0; a.addr = '127.0.0.1'
call SockBind srv, 'a.'
call SockListen srv, 5
call SockGetSockName srv, 'name.'
cli = SockSocket('AF_INET', 'SOCK_STREAM', 0)
call SockConnect cli, 'name.'
conn = SockAccept(srv)
do s over .array~of(srv, cli, conn)
  address system 'if [ -e /dev/fd/'s' ]; then echo open; else echo closed; fi'
end
call SockClose conn
call SockClose cli
call SockClose srv
::requires 'rxsock' library
```

```output
closed
closed
closed
```

r[rxsock.sockets.close]
`SockClose(socket)` and `SockSoClose(socket)` close the socket and answer `0`, or
`-1` with the error `9` for a number that is not an open descriptor, one that
was already closed included.

```rexx
a = SockSocket('AF_INET', 'SOCK_STREAM', 0)
b = SockSocket('AF_INET', 'SOCK_DGRAM', 0)
say SockClose(a) SockSoClose(b)
say SockClose(a) errno SockSoClose(b) errno
say SockClose(999) errno SockClose(-1) errno SockClose(1000000) errno
::requires 'rxsock' library
```

```output
0 0
-1 9 -1 9
-1 9 -1 9 -1 9
```

## Addresses

r[rxsock.sockets.address]
An address is given as a stem, named as a string that ends with a point: its field
`family` is `AF_INET` or its number `2`, its field `port` the port number, and its
field `addr` an Internet address in dotted form, where `0.0.0.0` is the address of
every interface of the host and `127.0.0.1` the loopback interface. A stem where
any of the three fields is not set is read as the address whose fields are all
zero, its family `0` included, whatever the fields that are set hold: it is not
the address `0.0.0.0` of the family `AF_INET`, and [the unset address
rule](r:rxsock.sockets.unset) says what a call does with it. A `port` of `0`
asks the system for a free port when the
socket is bound. A function that answers an address sets the three fields of the
stem it is given: `family` is the number `2`, `port` the port number and `addr`
the address in dotted form. `SockGetSockName(socket, address)` answers the address of the socket
itself with `0`, which is `0.0.0.0` and the port `0` for a socket that is not bound,
and `SockGetPeerName(socket, address)` that of the socket at the other end of a
connection, or `-1` with the error `ENOTCONN` where there is none.

```rexx
s = SockSocket('AF_INET', 'SOCK_STREAM', 0)
say SockGetSockName(s, 'n.') n.family n.addr n.port
a.family = 'AF_INET'; a.port = 0; a.addr = '127.0.0.1'
say SockBind(s, 'a.') errno
say SockGetSockName(s, 'n.') n.family n.addr (n.port > 0) (n.port < 65536)
say SockGetPeerName(s, 'p.') errno
say SockClose(s)
t = SockSocket('AF_INET', 'SOCK_STREAM', 0)
b.family = 2; b.port = 0
say SockBind(t, 'b.') SockGetSockName(t, 'n.') n.family n.addr (n.port > 0)
say SockClose(t)
u = SockSocket('AF_INET', 'SOCK_STREAM', 0)
drop a.
say SockBind(u, 'a.') SockGetSockName(u, 'n.') n.addr (n.port > 0)
a.family = 'AF_UNIX'; a.port = 0; a.addr = '127.0.0.1'
v = SockSocket('AF_INET', 'SOCK_STREAM', 0)
say SockBind(v, 'a.') errno
say SockClose(u) SockClose(v)
call try "SockBind(1)"
call try "SockGetSockName(1)"
exit
try:
  signal on syntax name e
  interpret 'say arg(1) ''=>'' ' arg(1)
  return
e: say arg(1) '->' condition('o')~code
  return
::requires 'rxsock' library
```

```output
0 2 0.0.0.0 0
0 0
0 2 127.0.0.1 1 1
-1 ENOTCONN
0
0 0 2 0.0.0.0 1
0
0 0 0.0.0.0 1
-1 EAFNOSUPPORT
0 0
SockBind(1) -> 88.901
SockGetSockName(1) -> 88.901
```

## A connection

r[rxsock.sockets.connection]
A server makes a stream socket, binds it with `SockBind(socket, address)`, and
calls `SockListen(socket, backlog)`, which lets the socket queue that many
connections that are not yet accepted. A client makes a stream socket and calls
`SockConnect(socket, address)` with the address of the server. All three answer `0`
or `-1`. `SockAccept(socket [, address])` takes the first queued connection
and answers the number of a new socket that is the server's end of it, with the
address of the client in the stem `address` where one is given; it waits for a
connection where none is queued, unless the socket is in non-blocking mode,
where it answers `-1` with the error `EWOULDBLOCK`. A connection to a listening socket of the same program is complete as soon
as `SockConnect` answers, before `SockAccept` is called, as long as the queue is not
full.
A stream socket connects once: a second `SockConnect` answers `-1` with the error
`EISCONN`. A connection to a port where no socket listens answers `-1` with the error
`ECONNREFUSED`, and a second bind of an address that another socket holds `-1`
with `EADDRINUSE`; a socket that is bound already answers `-1` with the error
`22` when it is bound again.

```rexx
srv = SockSocket('AF_INET', 'SOCK_STREAM', 0)
a.family = 'AF_INET'; a.port = 0; a.addr = '127.0.0.1'
say SockBind(srv, 'a.') SockListen(srv, 5)
say SockBind(srv, 'a.') errno
call SockGetSockName srv, 'name.'
say SockIoctl(srv, 'FIONBIO', 1) SockAccept(srv, 'p.') errno
say SockIoctl(srv, 'FIONBIO', 0)
cli = SockSocket('AF_INET', 'SOCK_STREAM', 0)
say SockConnect(cli, 'name.') errno
say SockConnect(cli, 'name.') errno
conn = SockAccept(srv, 'peer.')
say (conn > 2) (conn <> srv) (conn <> cli) peer.family peer.addr (peer.port > 0)
say SockGetPeerName(cli, 'q.') q.addr (q.port == name.port)
say SockGetSockName(conn, 'r.') r.addr (r.port == name.port)
say SockGetPeerName(conn, 's.') s.addr (s.port == peer.port)
say SockGetPeerName(srv, 't.') errno
other = SockSocket('AF_INET', 'SOCK_STREAM', 0)
say SockBind(other, 'name.') errno
say SockClose(other)
say SockClose(conn) SockClose(cli) SockClose(srv)
late = SockSocket('AF_INET', 'SOCK_STREAM', 0)
none.family = 'AF_INET'; none.port = 1; none.addr = '127.0.0.1'
say SockConnect(late, 'none.') errno
say SockClose(late)
::requires 'rxsock' library
```

```output
0 0
-1 22
0 -1 EWOULDBLOCK
0
0 0
-1 EISCONN
1 1 1 2 127.0.0.1 1
0 127.0.0.1 1
0 127.0.0.1 1
0 127.0.0.1 1
-1 ENOTCONN
-1 EADDRINUSE
0
0 0 0
-1 ECONNREFUSED
0
```

## Sending and receiving

r[rxsock.sockets.stream]
`SockSend(socket, data [, flags])` sends the bytes of `data` on a connected
socket and answers the number of bytes it sent, or `-1`. `SockRecv(socket,
variable, length [, flags])` receives at most `length` bytes, sets the variable
that `variable` names, a string as a name of a variable, to them, and answers the
number received, or `-1`; the variable is set to the null string where nothing
was received. It waits for data unless the socket is in non-blocking mode, and
answers `0` with the null string where the other end has finished sending, which
`SockShutDown(socket, how)` does with a `how` of `1`, for sending, `0` for
receiving or `2` for both, and answers `0`, or `-1` with the error `22` for
another `how`. Stream sockets keep the order of the bytes and not the bounds of
the calls, so that bytes that were sent by one call can be received by several.
`SockRecv` on a stream socket that is not connected, which includes one that listens, answers `-1` with the error
`ENOTCONN` at once and does not wait, and `SockSend` on one answers `-1` with the error the host gives
for it, `32` (`EPIPE`) on Linux and `ENOTCONN` on macOS. The flags are the words `MSG_OOB`,
`MSG_PEEK` and `MSG_DONTROUTE`, in either case, with blanks between them.

```rexx
srv = SockSocket('AF_INET', 'SOCK_STREAM', 0)
a.family = 'AF_INET'; a.port = 0; a.addr = '127.0.0.1'
call SockBind srv, 'a.'
call SockListen srv, 5
call SockGetSockName srv, 'name.'
cli = SockSocket('AF_INET', 'SOCK_STREAM', 0)
call SockConnect cli, 'name.'
conn = SockAccept(srv)
say SockSend(cli, 'hello') SockRecv(conn, 'data', 100) data
say SockSend(conn, 'back!') SockRecv(cli, 'part', 3) part SockRecv(cli, 'rest', 100) rest
say SockSend(cli, 'abcdef') SockRecv(conn, 'peek', 4, 'MSG_PEEK') peek SockRecv(conn, 'got', 100) got
say SockSend(cli, '') SockSend(cli, 'x', 'MSG_DONTROUTE')
say SockRecv(conn, 'one', 1) one
say SockShutDown(cli, 1) SockRecv(conn, 'eof', 100) '['eof']'
say SockSend(conn, 'tail') SockRecv(cli, 'tail', 100) tail
say SockShutDown(cli, 5) errno SockShutDown(conn, 2)
say SockClose(conn) SockClose(cli) SockClose(srv)
fresh = SockSocket('AF_INET', 'SOCK_STREAM', 0)
say SockRecv(fresh, 'v', 10) errno '['v']'
say SockSend(fresh, 'x') errno
say SockClose(fresh)
lst = SockSocket('AF_INET', 'SOCK_STREAM', 0)
call SockBind lst, 'a.'
call SockListen lst, 5
say SockRecv(lst, 'd', 10) errno
say SockRecvFrom(lst, 'd', 10, 0, 'f.') errno
::requires 'rxsock' library
```

```output
5 5 hello
5 3 bac 2 k!
6 4 abcd 6 abcdef
0 1
1 x
0 0 []
4 4 tail
-1 22 0
0 0 0
-1 ENOTCONN []
-1 32
0
-1 ENOTCONN
-1 ENOTCONN
```

r[rxsock.sockets.datagram]
Datagram sockets send messages that keep their bounds. `SockSendTo(socket, data
[, flags], address)` sends `data` to the address in the stem `address` from a
socket that need not be connected, and answers the number of bytes, or `-1`.
`SockRecvFrom(socket, variable, length [, flags], address)` receives one message
of at most `length` bytes, sets the variable to it, sets the stem `address` to the
address it came from, and answers the number of bytes. A message longer than
`length` is cut to it.

```rexx
a.family = 'AF_INET'; a.port = 0; a.addr = '127.0.0.1'
u1 = SockSocket('AF_INET', 'SOCK_DGRAM', 0)
u2 = SockSocket('AF_INET', 'SOCK_DGRAM', 'IPPROTO_UDP')
say SockBind(u1, 'a.') SockBind(u2, 'a.')
call SockGetSockName u1, 'n1.'
call SockGetSockName u2, 'n2.'
say SockSendTo(u2, 'datagram', 0, 'n1.')
say SockRecvFrom(u1, 'd', 100, 0, 'f.') d f.family f.addr (f.port == n2.port)
say SockSendTo(u2, 'x', 'n1.') SockSendTo(u2, 'again', 'n1.')
say SockRecvFrom(u1, 'd', 100, 'f.') d SockRecvFrom(u1, 'd', 100, 'f.') d
say SockSendTo(u2, 'truncated', 'n1.') SockRecvFrom(u1, 'd', 5, 'f.') d
say SockClose(u1) SockClose(u2)
::requires 'rxsock' library
```

```output
0 0
8
8 datagram 2 127.0.0.1 1
1 5
1 x 5 again
9 5 trunc
0 0
```

## An address with a field unset

r[rxsock.sockets.unset]
An address that [is read as all zeros](r:rxsock.sockets.address), because a
field of its stem is not set, has the family `0`, which is `AF_UNSPEC`. On
Linux, `SockConnect` then connects nothing: it answers `0` and dissolves any
association the socket has with a peer, so that a stream socket that was
connected loses its connection, and `SockGetPeerName` answers `-1` with the
error `ENOTCONN` afterwards. A stream socket that was not connected stays
unconnected and can still connect. A listening socket at the port that the stem
names, if it names one, receives no connection. `SockBind` binds the socket to
every interface and a free port, whatever port the stem names, and `SockSendTo`
on a datagram socket answers `-1` with the error `22` and sends nothing, whether
or not the socket is connected. A connection to the address `0.0.0.0` of the
family `AF_INET`, unlike one to the address read as all zeros, reaches this host
at `127.0.0.1`. On macOS, `SockBind` binds to every interface and a free
port, and `SockSendTo` answers `-1`. On systems other than Linux and macOS,
what the three calls do with an address read as all zeros is unspecified.
Where a connection to `0.0.0.0` goes outside Linux is unspecified.

```rexx
srv = SockSocket('AF_INET', 'SOCK_STREAM', 0)
a.family = 'AF_INET'; a.port = 0; a.addr = '0.0.0.0'
say SockBind(srv, 'a.') SockListen(srv, 5) SockGetSockName(srv, 'n.')
b.family = 'AF_INET'; b.port = n.port
c = SockSocket('AF_INET', 'SOCK_STREAM', 0)
say SockConnect(c, 'b.') SockGetPeerName(c, 'p.') errno
b.addr = '0.0.0.0'
d = SockSocket('AF_INET', 'SOCK_STREAM', 0)
say SockConnect(d, 'b.') SockGetPeerName(d, 'p.') p.addr (p.port = n.port)
say SockClose(c) SockClose(d) SockClose(srv)
::requires 'rxsock' library
```

```output
0 0 0
0 -1 ENOTCONN
0 0 127.0.0.1 1
0 0 0
```

```rexx
srv = SockSocket('AF_INET', 'SOCK_STREAM', 0)
a.family = 'AF_INET'; a.port = 0; a.addr = '127.0.0.1'
call SockBind srv, 'a.'
call SockListen srv, 5
call SockGetSockName srv, 'n.'
call SockIoctl srv, 'FIONBIO', 1
b.family = 'AF_INET'; b.addr = '127.0.0.1'
c = SockSocket('AF_INET', 'SOCK_STREAM', 0)
say SockConnect(c, 'b.') SockGetPeerName(c, 'p.') errno SockAccept(srv) errno
say SockConnect(c, 'n.') SockGetPeerName(c, 'p.') (p.port = n.port)
conn = SockAccept(srv)
say SockConnect(c, 'b.') SockGetPeerName(c, 'p.') errno
b.port = n.port; drop b.addr
s = SockSocket('AF_INET', 'SOCK_STREAM', 0)
say SockBind(s, 'b.') SockGetSockName(s, 'm.') m.addr (m.port > 0) (m.port = n.port)
u = SockSocket('AF_INET', 'SOCK_DGRAM', 0)
call SockBind u, 'a.'
call SockGetSockName u, 'un.'
call SockIoctl u, 'FIONBIO', 1
v = SockSocket('AF_INET', 'SOCK_DGRAM', 0)
drop un.port
say SockSendTo(v, 'x', 'un.') errno SockRecv(u, 'got', 10) errno
say SockClose(conn) SockClose(c) SockClose(s) SockClose(u) SockClose(v) SockClose(srv)
::requires 'rxsock' library
```

```output
0 -1 ENOTCONN -1 EWOULDBLOCK
0 0 1
0 -1 ENOTCONN
0 0 0.0.0.0 1 0
-1 22 -1 EWOULDBLOCK
0 0 0 0 0 0
```

r[rxsock.sockets.deviation.258]
On macOS, `SockConnect` with an address read as all zeros answers `-1` and a
stream socket can still connect. The system may assign it a local port. A stem
whose default value is the empty string supplies all three fields; with no
explicit fields it has the same results for these calls on macOS.

## Options and modes

r[rxsock.sockets.options]
`SockGetSockOpt(socket, level, option, variable)` sets the variable that `variable`
names to the value of a socket option and answers `0`, or `-1`;
`SockSetSockOpt(socket, level, option, value)` sets it and answers `0`, or `-1`.
`level` is `SOL_SOCKET`, and any other level raises `SYNTAX 40.1`. The options are
`SO_TYPE`, which is `STREAM`, `DGRAM` or `RAW` and cannot be set, `SO_ERROR`, a
number, that cannot be set, `SO_REUSEADDR`, `SO_KEEPALIVE`, `SO_DONTROUTE`,
`SO_BROADCAST` and `SO_OOBINLINE`, which are `0` or `1`, `SO_SNDBUF` and
`SO_RCVBUF`, sizes in bytes, `SO_LINGER`, two numbers `on` and `seconds` with a
blank between them, `SO_RCVTIMEO` and `SO_SNDTIMEO`, a time in milliseconds, and
`SO_DEBUG`, `SO_RCVLOWAT`, `SO_SNDLOWAT` and `SO_USELOOPBACK`, numbers. An
option that is not one of them answers `-1` with the error `ENOPROTOOPT`, and the
variable is `0` after a failed `SockGetSockOpt`. A value that is set for a
`SO_TYPE` or `SO_ERROR` answers `-1` without an error.

```rexx
s = SockSocket('AF_INET', 'SOCK_STREAM', 0)
d = SockSocket('AF_INET', 'SOCK_DGRAM', 0)
say SockGetSockOpt(s, 'SOL_SOCKET', 'SO_TYPE', 'v') v SockGetSockOpt(d, 'sol_socket', 'so_type', 'v') v
say SockGetSockOpt(s, 'SOL_SOCKET', 'SO_ERROR', 'v') v
say SockGetSockOpt(s, 'SOL_SOCKET', 'SO_REUSEADDR', 'v') v SockSetSockOpt(s, 'SOL_SOCKET', 'SO_REUSEADDR', 1) SockGetSockOpt(s, 'SOL_SOCKET', 'SO_REUSEADDR', 'v') v
say SockSetSockOpt(s, 'SOL_SOCKET', 'SO_KEEPALIVE', 1) SockGetSockOpt(s, 'SOL_SOCKET', 'SO_KEEPALIVE', 'v') v
say SockSetSockOpt(s, 'SOL_SOCKET', 'SO_KEEPALIVE', 0) SockGetSockOpt(s, 'SOL_SOCKET', 'SO_KEEPALIVE', 'v') v
say SockSetSockOpt(s, 'SOL_SOCKET', 'SO_LINGER', '1 5') SockGetSockOpt(s, 'SOL_SOCKET', 'SO_LINGER', 'v') v
say SockSetSockOpt(s, 'SOL_SOCKET', 'SO_RCVTIMEO', 1500) SockGetSockOpt(s, 'SOL_SOCKET', 'SO_RCVTIMEO', 'v') v
say SockSetSockOpt(d, 'SOL_SOCKET', 'SO_BROADCAST', 1) SockGetSockOpt(d, 'SOL_SOCKET', 'SO_BROADCAST', 'v') v
say SockSetSockOpt(s, 'SOL_SOCKET', 'SO_TYPE', 1) SockSetSockOpt(s, 'SOL_SOCKET', 'SO_ERROR', 1)
say SockSetSockOpt(s, 'SOL_SOCKET', 'SO_NOSUCH', 1) errno
say SockGetSockOpt(s, 'SOL_SOCKET', 'SO_NOSUCH', 'v') errno '['v']'
say SockGetSockOpt(999, 'SOL_SOCKET', 'SO_TYPE', 'v') errno
say SockSetSockOpt(999, 'SOL_SOCKET', 'SO_REUSEADDR', 1) errno
call try "SockGetSockOpt(s, 'SOL_TCP', 'SO_TYPE', 'v')"
call try "SockSetSockOpt(s, 'IPPROTO_TCP', 'SO_REUSEADDR', 1)"
call try "SockGetSockOpt(s, '', 'SO_TYPE', 'v')"
say SockClose(s) SockClose(d)
exit
try:
  signal on syntax name e
  interpret 'say arg(1) ''=>'' ' arg(1)
  return
e: say arg(1) '->' condition('o')~code
  return
::requires 'rxsock' library
```

```output
0 STREAM 0 DGRAM
0 0
0 0 0 0 1
0 0 1
0 0 0
0 0 1 5
0 0 1500
0 0 1
-1 -1
-1 ENOPROTOOPT
-1 ENOPROTOOPT [0]
-1 9
-1 9
SockGetSockOpt(s, 'SOL_TCP', 'SO_TYPE', 'v') -> 40.1
SockSetSockOpt(s, 'IPPROTO_TCP', 'SO_REUSEADDR', 1) -> 40.1
SockGetSockOpt(s, '', 'SO_TYPE', 'v') -> 40.1
0 0
```

r[rxsock.sockets.ioctl]
`SockIoctl(socket, command, value)` controls a socket and answers `0`, or `-1`. The
command `FIONBIO` puts the socket in non-blocking mode for a `value` that is not `0`
and in blocking mode for `0`. The command `FIONREAD` sets the variable that `value`
names to the number of bytes that can be received at once. Any other command
answers `-1`, and leaves `errno` as it was. In non-blocking mode a call that would
wait answers `-1` with the error `EWOULDBLOCK`.

```rexx
srv = SockSocket('AF_INET', 'SOCK_STREAM', 0)
a.family = 'AF_INET'; a.port = 0; a.addr = '127.0.0.1'
call SockBind srv, 'a.'
call SockListen srv, 5
call SockGetSockName srv, 'name.'
cli = SockSocket('AF_INET', 'SOCK_STREAM', 0)
call SockConnect cli, 'name.'
conn = SockAccept(srv)
say SockIoctl(cli, 'FIONREAD', 'n') n
say SockSend(conn, 'abc') SockIoctl(cli, 'fionread', 'n') n
say SockRecv(cli, 'd', 2) d SockIoctl(cli, 'FIONREAD', 'n') n
say SockIoctl(cli, 'FIONBIO', 1) SockRecv(cli, 'd', 100) d SockRecv(cli, 'd', 100) '['d']' errno
say SockIoctl(cli, 'FIONBIO', 0)
say SockIoctl(cli, 'FIOASYNC', 1)
say SockIoctl(999, 'FIONBIO', 1) errno
say SockClose(conn) SockClose(cli) SockClose(srv)
call try "SockIoctl(cli, 'FIONBIO', 'x')"
call try "SockIoctl(cli, 'FIONBIO')"
exit
try:
  signal on syntax name e
  interpret 'say arg(1) ''=>'' ' arg(1)
  return
e: say arg(1) '->' condition('o')~code
  return
::requires 'rxsock' library
```

```output
0 0
3 0 3
2 ab 0 1
0 1 c -1 [] EWOULDBLOCK
0
-1
-1 9
0 0 0
SockIoctl(cli, 'FIONBIO', 'x') -> 40.1
SockIoctl(cli, 'FIONBIO') -> 88.901
```

## Waiting for sockets

r[rxsock.sockets.select]
`SockSelect(read, write, except [, timeout])` asks which sockets are ready. Each
of the first three arguments is the name of a stem as a string that ends with a
point, whose tail `0` holds the number of sockets and whose tails `1` to that
number hold their numbers: the sockets to look at for reading, for writing and for
urgent data. An argument that is the null string, or that names no such stem,
looks at no sockets. `timeout` is a number of seconds, which may have a
fraction, and `0` asks without waiting; without it the call waits until a socket
is ready. The call answers the number of sockets that are ready. Where that is not `0`, it
sets each stem to the sockets of it that are ready, its tail `0` first, which is `0` for a
stem none of whose sockets is ready. A call that answers `0`, and one that answers `-1` because the
wait itself fails, as it does with `errno` `9`, the number of `EBADF`, for a socket that is
closed, set each stem to the sockets it lists, written as numbers: its tail `0` to their count,
and each of its tails from `1` to the socket it holds, so that ` 7 ` and `+7` become `7` and `1E1`
becomes `10`. A socket is
ready for reading where a read would not wait, which is also true of a listening
socket with a connection to accept and of a socket whose peer has closed it, and
ready for writing where a write would not wait. A call that finds no socket ready
before the time is up answers `0`. The sockets of the stems are those of this program.
An entry that has no value, that is not a whole number, that is negative or
that is greater than 2147483647 can be no socket: the call answers `-1` and
sets `errno` to `ENOTSOCK`. On Unix, an entry from 1024 up is more than a set
of descriptors holds: the call answers `-1` and sets `errno` to `22`, the
number of `EINVAL`. `ENOTSOCK` comes first, whichever of the three stems has
its entry, and either answer leaves the stems as they were.

```rexx
srv = SockSocket('AF_INET', 'SOCK_STREAM', 0)
a.family = 'AF_INET'; a.port = 0; a.addr = '127.0.0.1'
call SockBind srv, 'a.'
call SockListen srv, 5
call SockGetSockName srv, 'name.'
r.0 = 1; r.1 = srv
say SockSelect('r.', '', '', 0) r.0
r.0 = ' 1 '; r.1 = '+'srv
say SockSelect('r.', '', '', 0) '['r.0']' (r.1 == srv)
cli = SockSocket('AF_INET', 'SOCK_STREAM', 0)
call SockConnect cli, 'name.'
r.0 = 1; r.1 = srv
say SockSelect('r.', '', '', 0.2) r.0 (r.1 == srv)
conn = SockAccept(srv)
r.0 = 3; r.1 = srv; r.2 = cli; r.3 = conn
w.0 = 2; w.1 = cli; w.2 = conn
say SockSelect('r.', 'w.', '', 0) r.0 w.0 (w.1 == cli) (w.2 == conn)
say SockSend(conn, 'abc')
r.0 = 3; r.1 = srv; r.2 = cli; r.3 = conn
say SockSelect('r.', '', '', 1) r.0 (r.1 == cli)
say SockSelect('', '', '', 0) SockSelect('nostem.', 'none', '', 0)
w.0 = 2; w.1 = cli; w.2 = 5000
say SockSelect('', 'w.', '', 0) errno w.0 (w.1 == cli) w.2
e.0 = 1; e.1 = 'z'
say SockSelect('', 'w.', 'e.', 0) errno e.0 e.1
w.2 = -1
say SockSelect('', 'w.', '', 0) errno
gone = SockSocket('AF_INET', 'SOCK_STREAM', 0)
call SockClose gone
r.0 = '1.0'; r.1 = gone'.0'
say SockSelect('r.', '', '', 0) errno '['r.0']' (r.1 == gone)
say SockClose(conn) SockClose(cli) SockClose(srv)
::requires 'rxsock' library
```

```output
0 1
0 [1] 1
1 1 1
2 0 2 1 1
3
1 1 1
0 0
-1 22 2 1 5000
-1 ENOTSOCK 1 z
-1 ENOTSOCK
-1 9 [1] 1
0 0 0
```

## Hosts

r[rxsock.sockets.host]
`SockGetHostByName(name, host)` looks up the host `name` and answers `1` where it
found it and `0` where it did not. `SockGetHostByAddr(address, host [, family])`
looks it up by its address, with the family as the number `2` where it is given.
They set the stem `host`: its field `name` to the official name of the host,
`addr.0` to the number of its addresses, followed by the addresses in dotted
form in `addr.1` and on, `addr` to the address in `addr.1`, `addrtype` to
`AF_INET`, and `alias.0` to the number of other names of the host that the
lookup reports, followed by the names in `alias.1` and on. The order of the
addresses, and which other names a lookup reports, are unspecified: a lookup
may report no other names. A host that is given by an address in dotted form is
its own name and has no other names. `SockGetHostName()` answers the name of
this host. `SockGetHostId()` answers the first IPv4 address outside the
loopback range in interface-list order, the last interface included
([the deviation rule](r:rxsock.sockets.deviation.217)). If the list is
available and no address qualifies, it raises `SYNTAX 40.1`. If the system
cannot read the interface list, it answers `0.0.0.0`.

```rexx
say SockGetHostByName('127.0.0.1', 'h.') h.name h.addr h.addrtype h.alias.0
say SockGetHostByName('localhost', 'h.') (h.addr.0 >= 1) (h.addr == h.addr.1)
say SockGetHostByAddr('127.0.0.1', 'k.') k.addr k.addrtype
say SockGetHostByAddr('127.0.0.1', 'k.', 2)
say SockGetHostByAddr('x', 'k.')
say (length(SockGetHostName()) > 0)
::requires 'rxsock' library
```

```output
1 127.0.0.1 127.0.0.1 AF_INET 0
1 1 1
1 127.0.0.1 AF_INET
1
0
1
```

## Windows loopback sockets

r[rxsock.sockets.windows-loopback]
The `rxsock` library on Windows uses the Winsock identifiers returned by
`SockSocket` and `SockAccept`. On IPv4 loopback a program can connect and accept TCP sockets, send and receive bytes
over TCP and UDP, and wait for readiness with `SockSelect`. A waiting accept
or receive lets the interpreter run another activity that can supply the
connection or data. The exception set of `SockSelect` reports TCP
out-of-band data. A receive on a nonblocking socket without data answers
`-1` with `EWOULDBLOCK`.

## Deviations

r[rxsock.sockets.deviation.204]
A call that waits on a socket, `SockAccept`, `SockConnect`, `SockRecv`,
`SockRecvFrom`, `SockSend`, `SockSendTo` or `SockSelect`, lets another activity
run, and a `SockClose` or `SockSoClose` of that socket from another activity
ends the wait, an activity of another interpreter instance of the process
included. The call answers without looking at the socket again, since its
number can name another socket by then: a receive answers `0` and sets its
variable to the null string, as at the end of the stream; a send answers the
count it sent where it sent any, and `-1` with the error `9` where not; the
others answer `-1` with the error `9`. ooRexx leaves the call waiting after
the close: in the example below it prints `0 0` and goes on waiting. A
`SockSelect` there answers `1` and reports the closed socket ready instead
(Deviation 204).

```rexx
a.family = 'AF_INET'; a.port = 0; a.addr = '127.0.0.1'
srv = SockSocket('AF_INET', 'SOCK_STREAM', 0)
call SockBind srv, 'a.'; call SockListen srv, 5; call SockGetSockName srv, 'a.'
cli = SockSocket('AF_INET', 'SOCK_STREAM', 0)
call SockConnect cli, 'a.'
conn = SockAccept(srv)
receiving = .waiter~new~start('receive', cli)
accepting = .waiter~new~start('accept', srv)
call SysSleep 0.5
say SockClose(cli) SockClose(srv)
say 'receive' receiving~result
say 'accept' accepting~result
say SockClose(conn)
::requires 'rxsock' library
::class waiter
::method receive
  use arg socket
  return SockRecv(socket, 'data', 10) '['data']'
::method accept
  use arg socket
  return SockAccept(socket) errno
```

```output
0 0
receive 0 []
accept -1 9
0
```

r[rxsock.sockets.deviation.293]
A HALT that `halt` sends to the message an activity runs ends that activity's
wait in a call that waits on a socket, `SockAccept`, `SockConnect`,
`SockRecv`, `SockRecvFrom`, `SockSend`, `SockSendTo` or `SockSelect`, as a
HALT that a signal asks for does: the call answers `-1` with the error `4`,
the number of `EINTR`, a send that sent some answering its count, and the
activity takes the HALT at the end of the clause that waited. The first such
wait that the activity begins in the call it was running then, after the HALT
was asked for and before it takes it, ends at once in the same way. A wait
begun in a routine or method that the call goes on to call is not ended, as for
a HALT that a signal asks for. ooRexx goes on waiting until the call answers,
so the example is not run against it (Deviation 293).

```rexx
s = SockSocket('AF_INET', 'SOCK_STREAM', 0)
a.family = 'AF_INET'; a.port = 0; a.addr = '127.0.0.1'
call SockBind s, 'a.'; call SockListen s, 1
m = .w~new~start('accept', s)
call SysSleep 0.3
say m~halt
say m~result
::requires 'rxsock' library
::class w
::method accept
  use arg s
  signal on halt
  r = SockAccept(s)
  return 'not halted'
halt:
  return 'accept answered' r 'errno' errno
```

```output no-oracle
1
accept answered -1 errno 4
```

r[rxsock.sockets.deviation.217]
`SockGetHostId` examines every entry of the interface list, so it finds an
address that is outside the loopback range on the last interface alone. ooRexx
never examines the last entry of the list, whatever its address family: where
IPv6 is off and the only such address is on the last interface, it answers an
address that no interface has
(Deviation 217).

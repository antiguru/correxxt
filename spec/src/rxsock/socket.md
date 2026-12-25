---
element: "Socket"
kind: class
deviations: [215]
---

# Socket, InetAddress and HostInfo

The classes of `socket.cls` wrap the functions of [the rxsock library](index.md)
in objects: a `Socket` holds one socket, an `InetAddress` an address and a port,
and a `HostInfo` what a host lookup found. The classes are not preloaded. A
program makes them available with `::requires "socket.cls"`, and the file is
part of every installation; every example on this page names it. What every
function of the library shares holds for the methods that call them: a socket is
named by the number the system gives it, which depends on the run, so that an
example shows only that it is above `2`.

## Making a socket

r[rxsock.socket.new]
`.Socket~new(domain, type, protocol)` makes a socket as
[SockSocket](r:rxsock.sockets.socket) does. The three arguments are read in
either case, and when they are omitted they are `AF_INET`, `SOCK_STREAM` and
`0`. A domain other than `AF_INET` raises `SYNTAX 93.914`, and so do a type
other than `SOCK_STREAM`, `SOCK_DGRAM` and `SOCK_RAW` and a protocol other
than `0`, `IPPROTO_TCP` and `IPPROTO_UDP`. More than three arguments raise
`SYNTAX 93.902`. Given one argument, `new` makes a `Socket` that holds the
socket of that number, which is how `accept` makes the socket it answers; an
argument that is not a whole number above `0` raises `SYNTAX 88.905`, so that
a domain given alone is refused that way. A `Socket` that `new` refuses holds
no socket, so that reclaiming it closes none. The `string` of a `Socket` is
its socket's number. Its `errno` is `0` when `new` makes a socket; when `new`
is given a socket's number, `errno` is unspecified until a method sets it.
After each of its methods that calls a function of the library, `errno` is the
value that [the error rule](r:rxsock.index.errors) gives `errno` for that
call.

```rexx
s = .Socket~new
d = .Socket~new('af_inet', 'sock_dgram', 'ipproto_udp')
say s~class~id (s~string > 2) (d~string > 2) (s~string \= d~string) s~errno
t = .Socket~new(1000000)
say t~string t~close t~errno s~close
p = .Socket~new('AF_INET', 'SOCK_STREAM', 'IPPROTO_TCP')
say (p~string > 2) p~getOption('SO_TYPE') p~close
call try ".Socket~new('AF_INET6', 'SOCK_STREAM')"
call try ".Socket~new('AF_INET', 'SOCK_SEQPACKET')"
call try ".Socket~new('AF_INET', 'SOCK_STREAM', 'IPPROTO_SCTP')"
call try ".Socket~new('AF_INET', 'SOCK_STREAM', 0, 1)"
call try ".Socket~new('AF_INET')"
call try ".Socket~new(-1)"
call try ".Socket~new(2.5)"
say d~close
exit
try: procedure
  signal on syntax
  interpret 'x =' arg(1)
  say 'made'
  return
syntax: say condition('o')~code
  return
::requires "socket.cls"
```

```output
Socket 1 1 1 0
1000000 -1 9 0
1 STREAM 0
93.914
93.914
93.914
93.902
88.905
88.905
88.905
0
```

## Addresses and connections

r[rxsock.socket.connect]
`bind(address)`, `listen(backlog)` and `connect(address)` answer what
[SockBind](r:rxsock.sockets.address), [SockListen](r:rxsock.sockets.connection)
and [SockConnect](r:rxsock.sockets.connection) answer for the socket. An
`address` that is not an `InetAddress` raises `SYNTAX 88.914`, and a `backlog`
that is not a whole number of at least `0` raises `SYNTAX 88.904`. `accept`
answers a new `Socket` for the connection it takes, or `.nil` where it fails.
`getSockName` and `getPeerName` answer an `InetAddress` with the socket's own
address or its peer's, or `.nil` where the call fails, as `getPeerName` does for
a socket with no peer. The methods of a `Socket` take no argument they do not
list: one more raises `SYNTAX 93.902`. Every argument they list is required, and
leaving one out raises `SYNTAX 93.901`.

```rexx
srv = .Socket~new
say srv~bind(.InetAddress~new('127.0.0.1', 0)) srv~listen(5) srv~errno
me = srv~getSockName
say me~class~id me~address (me~port > 0) me~family
say srv~getPeerName srv~errno
cli = .Socket~new
say cli~connect(me) cli~errno
conn = srv~accept
say conn~class~id (conn~string > 2) (conn~string \= srv~string)
peer = conn~getPeerName
say peer~address (peer~port = cli~getSockName~port)
call try "srv~bind('127.0.0.1')"
call try "cli~connect(me~port)"
call try "srv~listen(-1)"
call try "srv~accept(1)"
say conn~close cli~close srv~close
exit
try: procedure expose srv cli me
  signal on syntax
  interpret 'x =' arg(1)
  say 'answered' x
  return
syntax: say condition('o')~code
  return
::requires "socket.cls"
```

```output
0 0 0
INETADDRESS 127.0.0.1 1 AF_INET
The NIL object ENOTCONN
0 0
Socket 1 1
127.0.0.1 1
88.914
88.914
88.904
93.902
0 0 0
```

## Sending and receiving

r[rxsock.socket.send]
`send(data)` answers the number of bytes it sent, as
[SockSend](r:rxsock.sockets.stream) does. `recv(length)` answers at most
`length` bytes of what arrived, the null string at the end of the stream, and
`.nil` where the call fails, as it does on a socket in non-blocking mode that
has nothing to read. A `length` that is not a whole number of at least `0`
raises `SYNTAX 88.911`. `ioctl(command, data)` sets the mode for `FIONBIO` as
[SockIoctl](r:rxsock.sockets.ioctl) does and answers `0`, and answers for
`FIONREAD` the number of bytes already received and not yet read. Any other
command answers `.nil` and leaves `errno` as it was. Where the call fails it
answers `.nil`.

```rexx
srv = .Socket~new
call check srv~bind(.InetAddress~new('127.0.0.1', 0)), srv~listen(1)
cli = .Socket~new
call check cli~connect(srv~getSockName)
conn = srv~accept
say cli~send('hello') cli~errno
say conn~ioctl('FIONREAD', 0)
say conn~recv(3) conn~recv(10)
say conn~ioctl('FIONBIO', 1) conn~recv(10) conn~errno
say conn~ioctl('NOSUCH', 0) conn~errno
say cli~close conn~ioctl('FIONBIO', 0) '['conn~recv(10)']' conn~errno
call try "conn~recv(-1)"
call try "conn~recv(1.5)"
call try "conn~send()"
say conn~close srv~close
exit
check: return
try: procedure expose conn
  signal on syntax
  interpret 'x =' arg(1)
  say 'answered' x
  return
syntax: say condition('o')~code
  return
::requires "socket.cls"
```

```output
5 0
5
hel lo
0 The NIL object EWOULDBLOCK
The NIL object EWOULDBLOCK
0 0 [] 0
88.911
88.911
93.901
0 0
```

r[rxsock.socket.close]
`close` closes the socket and answers `0`. A socket that is already closed
answers `-1` with `errno` set to `9`, and the methods that answer an object or
`.nil` answer `.nil` on it, with the same `errno`.

```rexx
s = .Socket~new
say s~close s~errno
say s~close s~errno
say s~accept s~errno
say s~getSockName s~errno
say s~getOption('SO_TYPE') s~errno
::requires "socket.cls"
```

```output
0 0
-1 9
The NIL object 9
The NIL object 9
The NIL object 9
```

r[rxsock.socket.activities]
While one activity waits in `send`, `recv` or `connect` of a socket, `close`,
`string`, `errno`, `getOption`, `getPeerName` and `getSockName` of it answer in
another, and so does `send` while it is `recv` that waits.

```rexx
srv = .Socket~new
srv~~bind(.InetAddress~new('127.0.0.1', 0))~listen(5)
do waits over .array~of('send', copies('x', 30000000)), .array~of('recv', 10)
  cli = .Socket~new
  cli~connect(.InetAddress~new('127.0.0.1', srv~getSockName~port))
  peer = srv~accept
  sent = .Message~new(cli, waits[1], 'i', waits[2])~~start
  call SysSleep 0.3
  waiting = \sent~completed
  asked = .Message~new(.asker~new, 'ask', 'i', cli)~~start
  do 100 until asked~completed
    call SysSleep 0.05
  end
  say waits[1] 'waits' waiting 'answered' asked~completed
  peer~close
  sent~result
  asked~result
end
srv~close
::class asker
::method ask
  use arg socket
  return socket~string socket~errno socket~getOption('SO_TYPE') -
    socket~getSockName~port socket~getPeerName~port socket~close
::requires "socket.cls"
```

```output
send waits 1 answered 1
recv waits 1 answered 1
```

## Options

r[rxsock.socket.options]
`getOption(name)` answers the value of the socket option `name` as
[SockGetSockOpt](r:rxsock.sockets.options) reads it at the level `SOL_SOCKET`,
and `setOption(name, value)` sets it and answers `0`. Both answer `.nil` where
the call fails. A name is one of `SO_DEBUG`, `SO_REUSEADDR`, `SO_TYPE`,
`SO_ERROR`, `SO_DONTROUTE`, `SO_BROADCAST`, `SO_SNDBUF`, `SO_RCVBUF`,
`SO_KEEPALIVE`, `SO_OOBINLINE`, `SO_LINGER`, `SO_RCVLOWAT`, `SO_SNDLOWAT`,
`SO_RCVTIMEO`, `SO_SNDTIMEO` and `SO_USELOOPBACK`, read in either case, and any
other name raises `SYNTAX 93.914`. The value of `SO_LINGER` is two words,
whether to linger and for how many seconds, and what a value that is not two
whole numbers sets is unspecified; the value of any other option is a whole
number, and one that is not raises `SYNTAX 93.907`.

```rexx
s = .Socket~new
say s~getOption('SO_TYPE') s~getOption('so_reuseaddr') s~getOption('SO_ERROR')
say s~setOption('SO_REUSEADDR', 1) s~getOption('SO_REUSEADDR')
say s~setOption('so_linger', '1 5') s~getOption('SO_LINGER')
say s~setOption('SO_KEEPALIVE', 1) s~getOption('SO_KEEPALIVE')
call try "s~getOption('SO_NOSUCH')"
call try "s~setOption('TCP_NODELAY', 1)"
call try "s~setOption('SO_REUSEADDR', 'yes')"
call try "s~setOption('SO_REUSEADDR', 1.5)"
say s~close
say s~getOption('SO_TYPE') s~errno s~setOption('SO_REUSEADDR', 1) s~errno
exit
try: procedure expose s
  signal on syntax
  interpret 'x =' arg(1)
  say 'answered' x
  return
syntax: say condition('o')~code
  return
::requires "socket.cls"
```

```output
STREAM 0 0
0 1
0 1 5
0 1
93.914
93.914
93.907
93.907
0
The NIL object 9 The NIL object 9
```

## Datagrams

r[rxsock.socket.recvfrom]
`recvFrom(length, address)` receives one message of at most `length` bytes on a
datagram socket, as [SockRecvFrom](r:rxsock.sockets.datagram) does, answers it,
and sets the `address`, `port` and `family` of the `InetAddress` given as
`address` to where the message came from. Where the call fails it answers
`.nil`. A `length` that is not a whole number above `0` raises `SYNTAX 88.905`,
and an `address` that is not an `InetAddress` raises `SYNTAX 88.914`.

```rexx
u = .Socket~new('AF_INET', 'SOCK_DGRAM', 0)
say u~bind(.InetAddress~new('127.0.0.1', 0))
call SockGetSockName u~string, 'to.'
v = SockSocket('AF_INET', 'SOCK_DGRAM', 0)
say SockSendTo(v, 'datagram', 'to.')
call SockGetSockName v, 'mine.'
from = .InetAddress~new('0.0.0.0', 0)
say u~recvFrom(4, from) from~address (from~port = mine.port) from~family
call try "u~recvFrom(0, from)"
call try "u~recvFrom(10, 'address')"
say u~close SockClose(v)
exit
try: procedure expose u from
  signal on syntax
  interpret 'x =' arg(1)
  say 'answered' x
  return
syntax: say condition('o')~code
  return
::requires "socket.cls"
```

```output
0
8
data 127.0.0.1 1 AF_INET
88.905
88.914
0 0
```

## Waiting on several sockets

r[rxsock.socket.select]
`select(reads, writes, excepts, timeout)` waits, as
[SockSelect](r:rxsock.sockets.select) does, until a socket of the three Arrays
of `Socket`s is ready to be read, ready to be written, or has an exceptional
condition, or until `timeout` seconds pass. It answers the number of ready
sockets, or `.nil` where the call fails. Each Array then holds those of its own
items that are ready, in their order, and all three are empty when none is. An
argument of the three that is not an Array raises `SYNTAX 88.914`. The socket
that `select` is sent to plays no part in the wait.

```rexx
srv = .Socket~new
call check srv~bind(.InetAddress~new('127.0.0.1', 0)), srv~listen(1)
cli = .Socket~new
call check cli~connect(srv~getSockName)
conn = srv~accept
r = .array~of(srv, conn); w = .array~of(cli); e = .array~new
say srv~select(r, w, e, 0) r~items (w[1] == cli) e~items
call check cli~send('x')
r = .array~of(srv, conn); w = .array~new
say srv~select(r, w, e, 1) r~items (r[1] == conn) w~items
r = .array~of(srv)
say srv~select(r, w, e, 0) r~items w~items e~items
call try "srv~select('x', w, e, 0)"
call try "srv~select(r, w, .list~new, 0)"
t = .Socket~new
call check t~close
say t~select(.array~new, .array~of(cli), .array~new, 0)
say conn~close cli~close srv~close
exit
check: return
try: procedure expose srv r w e
  signal on syntax
  interpret 'x =' arg(1)
  say 'answered' x
  return
syntax: say condition('o')~code
  return
::requires "socket.cls"
```

```output
1 0 1 0
1 1 1 0
0 0 0 0
88.914
88.914
1
0 0 0
```

## InetAddress

r[rxsock.socket.inetaddress]
`.InetAddress~new(address, port, family)` makes an address. `address` is a
dotted decimal address, a host name, which is replaced by the address that a
lookup finds for it, or `INADDR_ANY`, read in either case and kept as it is
given. A name that the lookup does not find raises `SYNTAX 93.953`. `port` is a
whole number from `0` to `65535`, and any other value raises `SYNTAX 88.907`.
`family` is `AF_INET`, read in either case, which is also its value when it is
omitted, and any other family raises `SYNTAX 93.914`. `address` and `port` are
required: leaving one out raises `SYNTAX 93.901`. The attributes `address`,
`port` and `family` answer the three, and assigning one checks it as `new` does;
an assignment that raises a condition leaves the attribute as it was
([the deviation rule](r:rxsock.socket.deviation.215)). `makeStem` answers a new
stem whose `!ADDR`, `!PORT` and `!FAMILY` hold the three.

```rexx
a = .InetAddress~new('127.0.0.1', 80)
say a~class~id a~address a~port a~family
b = .InetAddress~new('localhost', 65535, 'af_inet')
say b~address b~port b~family
c = .InetAddress~new('inaddr_any', 0)
say c~address c~port
a~address = '10.0.0.1'; a~port = 8080
say a~address a~port
stem. = a~makeStem
say stem.!addr stem.!port stem.!family
call try ".InetAddress~new('127.0.0.1')"
call try ".InetAddress~new('127.0.0.1', 65536)"
call try ".InetAddress~new('127.0.0.1', 'http')"
call try ".InetAddress~new('127.0.0.1', 80, 'AF_INET6')"
call try ".InetAddress~new(copies('a', 64)'.invalid', 80)"
call try "a~port = -1"
exit
try: procedure expose a
  signal on syntax
  interpret arg(1)
  say 'done'
  return
syntax: say condition('o')~code
  return
::requires "socket.cls"
```

```output
INETADDRESS 127.0.0.1 80 AF_INET
127.0.0.1 65535 AF_INET
inaddr_any 0
10.0.0.1 8080
10.0.0.1 8080 AF_INET
93.901
88.907
88.907
93.914
93.953
88.907
```

## HostInfo

r[rxsock.socket.hostinfo]
`.HostInfo~new(host)` looks a host up by its dotted decimal address, as
[SockGetHostByAddr](r:rxsock.sockets.host) does, or by its name, as
`SockGetHostByName` does. For a host that is found, `name` answers the name the
lookup gives, `addr` an Array of all its addresses in an unspecified order,
`address` the first of them, and `alias` an Array of the other names the lookup
reports, which may be none. For a host that is not found, `name` answers
`host` as it was given, `address` the null string, and `addr` and `alias` empty
Arrays. A `host` that is the null string or is left out raises `SYNTAX 93.901`.
`makeStem` answers a new stem whose `!NAME`, `!ADDR` and `!ADDRTYPE` hold the
name, the first address and `AF_INET`, and whose `!ADDR.` and `!ALIAS.` list the
two Arrays with their counts at `0`. The
class methods `gethostbyname(name)` and `gethostbyaddr(address)` of `Socket`
answer a new `HostInfo` for their argument, and `gethostname` answers what
[SockGetHostName](r:rxsock.sockets.host) answers.

```rexx
h = .HostInfo~new('localhost')
say h~class~id (h~name \== '') h~address h~addr~class~id (h~addr~items >= 1) h~addr[1] h~alias~class~id
h = .Socket~gethostbyname('localhost')
say h~class~id h~address
h = .Socket~gethostbyaddr('127.0.0.1')
say h~class~id h~address
bad = copies('a', 64)'.invalid'
h = .HostInfo~new(bad)
say (h~name == bad) '['h~address']' h~addr~items h~alias~items
stem. = .HostInfo~new('127.0.0.1')~makeStem
say (stem.!name \== '') stem.!addr stem.!addrtype stem.!addr.0 stem.!addr.1
say (.Socket~gethostname == SockGetHostName())
call try ".HostInfo~new('')"
call try ".HostInfo~new()"
call try ".Socket~gethostbyname()"
exit
try: procedure
  signal on syntax
  interpret 'x =' arg(1)
  say 'made'
  return
syntax: say condition('o')~code
  return
::requires "socket.cls"
```

```output
HOSTINFO 1 127.0.0.1 Array 1 127.0.0.1 Array
HOSTINFO 127.0.0.1
HOSTINFO 127.0.0.1
1 [] 0 0
1 127.0.0.1 AF_INET 1 127.0.0.1
1
93.901
93.901
93.901
```

## Deviations

r[rxsock.socket.deviation.215]
An assignment to the `address`, `port` or `family` attribute of an
`InetAddress` that raises a condition leaves the attribute's value as it was.
ooRexx keeps the refused value and then raises the condition: in the example
below it prints `-1`, `http`, `AF_INET6` and the long name in place of the
values that came before (Deviation 215).

```rexx
a = .InetAddress~new('127.0.0.1', 80)
call try 'a~port = -1'
call try "a~port = 'http'"
call try "a~family = 'AF_INET6'"
call try "a~address = copies('a', 64)'.invalid'"
say a~address a~port a~family
exit
try: procedure expose a
  signal on syntax
  interpret arg(1)
  say 'done'
  return
syntax: say condition('o')~code a~address a~port a~family
  return
::requires "socket.cls"
```

```output
88.907 127.0.0.1 80 AF_INET
88.907 127.0.0.1 80 AF_INET
93.914 127.0.0.1 80 AF_INET
93.953 127.0.0.1 80 AF_INET
127.0.0.1 80 AF_INET
```

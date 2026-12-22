---
element: "socket options"
kind: concept
deviations: [229]
---

# Socket options

Every socket class of [the ooSockets package](index.md) has the same option
names, asked and set with `option`, listed with `options`, and, for the
options a program sets most, attributes. What value an option has on a new
socket is the system's, so that the examples show only what holds on every
system. A method on this page that takes no arguments raises `SYNTAX 93.902`
when given one ([the deviation rule](r:oosockets.tcpsocket.deviation.223)).

## The names

r[oosockets.options.names]
The names are `IPV6_TCLASS`, `IPV6_UNICAST_HOPS`, `IPV6_V6ONLY`, `IP_TOS`,
`IP_TTL`, `SO_BROADCAST`, `SO_DEBUG`, `SO_DONTROUTE`, `SO_ERROR`,
`SO_KEEPALIVE`, `SO_LINGER`, `SO_OOBINLINE`, `SO_RCVBUF`, `SO_RCVLOWAT`,
`SO_RCVTIMEO`, `SO_REUSEADDR`, `SO_REUSEPORT`, `SO_SNDBUF`, `SO_SNDLOWAT`,
`SO_SNDTIMEO`, `SO_TYPE`, `SO_USELOOPBACK`, `TCP_KEEPCNT`, `TCP_KEEPIDLE`,
`TCP_KEEPINTVL` and `TCP_NODELAY`, on every system and for every class. A name
is matched in either case.

r[oosockets.options.family]
`IP_TOS` and `IPV6_TCLASS` are one option, the traffic class, and `IP_TTL` and
`IPV6_UNICAST_HOPS` another, the hop limit: either name asks or sets the one
of the socket's own family.

r[oosockets.options.unix]
A `UnixSocket` and a `UnixServerSocket` have none of the options of TCP and
IP: `IPV6_TCLASS`, `IPV6_UNICAST_HOPS`, `IPV6_V6ONLY`, `IP_TOS`, `IP_TTL`,
`SO_BROADCAST`, `SO_DONTROUTE`, `SO_KEEPALIVE`, `SO_OOBINLINE`,
`SO_USELOOPBACK`, `TCP_KEEPCNT`, `TCP_KEEPIDLE`, `TCP_KEEPINTVL` and
`TCP_NODELAY`. Asking or setting one of them, or setting one of the attributes
`noDelay`, `keepAlive`, `keepAliveIdle`, `keepAliveInterval` and
`keepAliveCount`, raises `SYNTAX 88.938`; the attributes read `.nil`.

## option

r[oosockets.options.option]
`option(name [, value])` returns the option's value as a string: a number,
`0` or `1` for an option that is on or off, the type's name (`STREAM`,
`DGRAM`) for `SO_TYPE`, and the error's name, or `0` for none, for
`SO_ERROR`, which it then clears. With a value, it sets the option first and
returns what it is then, which the system may have changed: it may round a
buffer size, for one. The name is required (`SYNTAX 93.901`) and must have a
string value (`88.909`); a name that is not one of the names raises `88.917`
([the unknown name rule](r:oosockets.options.unknown)).
A value must be a whole number (`88.903`), `0` or `1` for an option that is on
or off (`88.927`), and more than 0 for `TCP_KEEPCNT`, `TCP_KEEPIDLE` and
`TCP_KEEPINTVL` (`88.905`); the options of the traffic class and the hop
limit take the numbers [the range rule](r:oosockets.options.range) gives, and
the buffer sizes those [the sizes rule](r:oosockets.options.sizes) gives.
An
option the system does not take raises
`SYNTAX 48.3` with the option's name before the words of the error.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
say c~option("so_type") c~option("SO_ERROR")
say c~option("SO_KEEPALIVE", 1) c~option("TCP_NODELAY", 1) c~noDelay
say c~option("TCP_KEEPIDLE", 30) c~keepAliveIdle
call try 'c~option("SO_PEERCRED")'
call try 'c~option("SO_KEEPALIVE", 2)'
call try 'c~option("TCP_KEEPCNT", 0)'
call try 'c~option()'
c~close; srv~close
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
STREAM 0
1 1 1
30 30
88.917
88.927
88.905
93.901
```

r[oosockets.options.range]
`IP_TOS` and `IPV6_TCLASS` take 0 to 255, `IP_TTL` takes 1 to 255, and
`IPV6_UNICAST_HOPS` takes -1 to 255, where -1 sets the system's default; on
an IPv4 socket it sets `IP_TTL` to -1, which a system that does not take it
refuses with `SYNTAX 48.3`. The
bounds are those of the name the program gives, whichever option of the
socket's family it sets ([the family rule](r:oosockets.options.family)). A
whole number outside them raises `SYNTAX 88.907` with the bounds and the value
as given, before the socket is asked, so that a closed socket raises it too.

```rexx
u4 = .UDPSocket~new(0, "127.0.0.1")
u6 = .UDPSocket~new(0, "::1")
call try 'u4~option("IP_TOS", 300)'
call try 'u4~option("IP_TTL", 0)'
call try 'u6~option("IP_TTL", 0)'
call try 'u6~option("IPV6_UNICAST_HOPS", 256)'
say u4~option("IP_TOS", 40) (u6~option("IPV6_UNICAST_HOPS", -1) > 0)
u4~close; u6~close
call try 'u4~option("IPV6_TCLASS", -1)'
exit
try:
  signal on syntax name bad
  interpret arg(1)
  return
bad: say condition("o")~code condition("o")~additional~makeString("L", " ")
  return
::requires "oosockets.cls"
```

```output
88.907 value 0 255 300
88.907 value 1 255 0
88.907 value 1 255 0
88.907 value -1 255 256
40 1
88.907 value 0 255 -1
```

r[oosockets.options.sizes]
`SO_RCVBUF` and `SO_SNDBUF` of a server socket (a `TCPServerSocket`, a
`TLSServerSocket` or a `UnixServerSocket`) and of a datagram socket (a
`UDPSocket` or a `MulticastSocket`) take what `receiveBufferSize` and
`sendBufferSize` take, a whole number more than 0. Any other value raises
`SYNTAX 88.905` with the attribute's name and the value, before the socket is
asked, so that a closed socket raises it too. A `TCPSocket`, a `TLSSocket` and
a `UnixSocket` take any whole number there and give it to the system as it is,
which makes it a size it has or refuses it as it refuses any option ([the
option rule](r:oosockets.options.option)): Linux makes 0 and -1 a size, and
macOS refuses 0.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
u = .UDPSocket~new(0, "127.0.0.1")
call try 'u~option("SO_RCVBUF", 0)'
call try 'srv~option("SO_SNDBUF", "x")'
call try 'srv~option("SO_SNDBUF", 1.5)'
call asks 'c~option("SO_RCVBUF", 0)'
say datatype(u~option("SO_RCVBUF", 4096), "W")
u~close
call try 'u~option("SO_SNDBUF", -1)'
c~close; srv~close
exit
try:
  signal on syntax name bad
  interpret arg(1)
  return
bad: say condition("o")~code condition("o")~additional~makeString("L", " ")
  return
asks:
  signal on syntax name refused
  interpret arg(1)
  say "asked the system"
  return
refused: e = condition("o")
  if e~code~left(3) == "48." then say "asked the system"
  else say e~code e~additional~makeString("L", " ")
  return
::requires "oosockets.cls"
```

```output
88.905 receiveBufferSize 0
88.905 sendBufferSize x
88.905 sendBufferSize 1.5
asked the system
1
88.905 sendBufferSize -1
```

r[oosockets.options.unknown]
The `SYNTAX 88.917` of a name that is not an option's names the class whose
`options` lists the names: the nearest of the package's socket classes the
socket is an instance of, so that a socket of a subclass the program defines
names the package's class it inherits from.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
m = .MulticastSocket~new(0)
o = .Own~new(0, "127.0.0.1")
do s over srv, m, o
  do
    s~option("NO_SUCH")
  catch c = syntax
    parse value c~additional[2] with " ." class "~"
    say c~code class
  end
end
m~close; o~close; srv~close
::requires "oosockets.cls"
::class Own subclass UDPSocket
```

```output
88.917 TCPServerSocket
88.917 MulticastSocket
88.917 UDPSocket
```

r[oosockets.options.readonly]
`SO_TYPE`, `SO_ERROR`, `SO_REUSEADDR`, `SO_REUSEPORT` and `IPV6_V6ONLY` can
only be asked (`SYNTAX 88.936` when set). `SO_REUSEADDR` is `1` for a server
and `0` for a connection, and `SO_REUSEPORT` is `0`.

r[oosockets.options.own]
`SO_RCVTIMEO` is `readTimeout` (`acceptTimeout` for a server) and
`SO_SNDTIMEO` is `writeTimeout`, in milliseconds to the nearest and `0` for
none; they are set through those attributes (`SYNTAX 88.937`). A server's
`SO_SNDTIMEO` is `0` and cannot be set (`88.936`).

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
c~readTimeout = 1.5
say c~option("SO_RCVTIMEO") c~option("SO_SNDTIMEO") c~option("SO_REUSEADDR")
say srv~option("SO_REUSEADDR") srv~option("SO_REUSEPORT")
call try 'c~option("SO_TYPE", 1)'
call try 'c~option("SO_RCVTIMEO", 10)'
call try 'srv~option("SO_SNDTIMEO", 10)'
c~close; srv~close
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
1500 0 0
1 0
88.936
88.937
88.936
```

r[oosockets.options.linger]
`SO_LINGER` is two numbers: `1` or `0` for on or off, and the seconds, which
are not negative and may have a fraction, as `linger`'s. Set on, it sets
`linger` to the seconds; set off, it sets `linger` to `.nil`, whatever the
seconds. On with `0` seconds is what `abort` does, and raises
`SYNTAX 88.937`; any other value raises `88.917`. It reads `1` and `linger`
while `linger` is set, and `0 0` otherwise, so that what it reads can be set
again ([the deviation rule](r:oosockets.options.deviation.229)). A server has no `SO_LINGER` of its
own: it reads `0 0`, and setting it raises `88.938`.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
say c~option("SO_LINGER") c~option("SO_LINGER", " 1   7 ") c~linger
say c~option("SO_LINGER", "0 9") (c~linger == .nil)
call try 'c~option("SO_LINGER", "1 0")'
call try 'c~option("SO_LINGER", "1 -1")'
call try 'c~option("SO_LINGER", "1")'
call try 'srv~option("SO_LINGER", "1 1")'
c~close; srv~close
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
0 0 1 7 7
0 0 1
88.937
88.917
88.917
88.938
```

r[oosockets.options.absent]
Where the system has no such option, asking or setting it raises
`SYNTAX 48.3` with `ENOPROTOOPT` and `not supported on this system` after the
option's name.

r[oosockets.options.server]
A server that listens on several addresses sets an option on each of them,
and asks it of the first. A failure on the first raises.

r[oosockets.options.closed]
Once the socket is closed, the options the package answers itself
(`SO_LINGER`, `SO_RCVTIMEO`, `SO_SNDTIMEO`, `SO_REUSEADDR`, `SO_REUSEPORT`)
read as before, `SO_KEEPALIVE`, `TCP_NODELAY`, `SO_RCVBUF` and `SO_SNDBUF`
read `0`, and `TCP_KEEPCNT`, `TCP_KEEPIDLE` and `TCP_KEEPINTVL` read what was
set, or `.nil`. Any other option, and setting one of the system's, raises
`SYNTAX 48.3` with `EBADF`, [the kind](r:oosockets.index.errors.kind)
`CLOSED`, and the option's name before `socket is closed`, for a server too. Setting an attribute of a closed server raises
`the server socket is closed`, as its other methods do
([the attributes](r:oosockets.options.attributes)).

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
c~keepAliveCount = 4
c~close
say c~option("SO_RCVBUF") c~option("TCP_KEEPCNT") c~option("SO_REUSEADDR")
say c~option("TCP_KEEPIDLE") == .nil
u = .UDPSocket~new(0, "127.0.0.1")
u~close
srv~close
cases = .array~of("c~option('SO_TYPE')", "c~option('SO_RCVBUF', 4096)", -
                  "u~option('SO_RCVBUF', 4096)", "srv~option('SO_RCVBUF', 4096)")
do code over cases
  do
    interpret "x =" code
    say "no failure"
  catch e = syntax
    say e~code e~additional[2] e~additional[6]
  end
end
::requires "oosockets.cls"
```

```output
0 4 0
1
48.3 EBADF CLOSED
48.3 EBADF CLOSED
48.3 EBADF CLOSED
48.3 EBADF CLOSED
```

## options

r[oosockets.options.options]
`options` returns a new `StringTable` of the names the socket's class has and
what `option` returns for each, `.nil` where `option` raises. A class has every
name but those it leaves out: a `UDPSocket` and a `MulticastSocket` leave out
`SO_KEEPALIVE`, `SO_LINGER`, `SO_OOBINLINE`, `TCP_KEEPCNT`, `TCP_KEEPIDLE`,
`TCP_KEEPINTVL` and `TCP_NODELAY`, which are those of a connection, and a Unix
socket the names [it has none of](r:oosockets.options.unix). `SO_ERROR` is
always `.nil` in it, so that asking does not clear an error.

r[oosockets.options.class]
`options`, sent to a class, returns the same for a new socket of the class: a
connection over IPv4 for `TCPSocket` (over IPv6 for the names only IPv6 has),
a server for any address for `TCPServerSocket`, a Unix domain socket for
`UnixSocket` and `UnixServerSocket`.

```rexx
t = .TCPSocket~options
say t~items t["SO_TYPE"] t["SO_REUSEADDR"] (t["SO_ERROR"] == .nil)
say .TCPServerSocket~options["SO_REUSEADDR"] .UnixSocket~options~items
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
c~noDelay = 1
say c~options["TCP_NODELAY"] c~options~class~id
c~close; srv~close
::requires "oosockets.cls"
```

```output
26 STREAM 0 1
1 12
1 StringTable
```

r[oosockets.options.datagram]
A [`UDPSocket`](udpsocket.md) and a [`MulticastSocket`](multicastsocket.md)
have the names a `TCPSocket` has, with these differences. `SO_RCVTIMEO` is
`receiveTimeout` in milliseconds, and setting it raises `SYNTAX 88.937`;
`SO_SNDTIMEO` is `sendTimeout` in milliseconds, and setting it raises
`88.937`; `SO_LINGER` is `0 0`,
and setting it raises `88.938`, for there is no connection to linger on. `SO_REUSEADDR`
and `SO_REUSEPORT` are 0, and 1 for a `MulticastSocket`, and cannot be set.
`SO_BROADCAST` is the attribute `broadcast`, and `SO_RCVBUF` and `SO_SNDBUF`
are `receiveBufferSize` and `sendBufferSize`: they read 0 once the socket is
closed, and setting one of these attributes then raises `the UDP socket is
closed`. The options of TCP are the system's, which refuses them for a UDP socket
(`SYNTAX 48.3`). Of a socket on several addresses, an option is
set on each and asked of the first. The class method `options` answers for a
new socket on every address, IPv6 and IPv4.

```rexx
u = .UDPSocket~new(0, "127.0.0.1")
u~receiveTimeout = 2.5
say u~option("SO_RCVTIMEO") u~option("SO_TYPE") u~option("SO_LINGER")
signal on syntax
u~option("SO_LINGER", 1)
syntax:
say condition("o")~code
say .UDPSocket~options["SO_REUSEADDR"] .MulticastSocket~options["SO_REUSEPORT"]
say .UDPSocket~options~items u~options~items (.UDPSocket~options~hasIndex("TCP_NODELAY"))
u~close
say u~option("SO_BROADCAST") u~option("SO_RCVBUF")
::requires "oosockets.cls"
```

```output
2500 DGRAM 0 0
88.938
0 1
19 19 0
0 0
```

## The attributes

r[oosockets.options.attributes]
A `TCPSocket` has the attributes `noDelay`, `keepAlive`, `keepAliveIdle`,
`keepAliveInterval`, `keepAliveCount`, `linger`, `receiveBufferSize` and
`sendBufferSize`; a `TCPServerSocket` has `receiveBufferSize` and
`sendBufferSize`. Setting one that is the system's option on a closed socket
raises `SYNTAX 48.3` with `socket is closed` (`the server socket is closed`),
without the option's name, as does a failure of the system.

r[oosockets.options.nodelay]
`noDelay` is `TCP_NODELAY`: `.true` when small writes are sent at once rather
than gathered, `.false` once the socket is closed. It is set to `0` or `1`
exactly (`SYNTAX 88.927`). Setting it on a closed socket raises `NOTREADY`, as
a write does, and the description is then `NOTREADY:closed`.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
c~noDelay = 1
say c~noDelay
signal on syntax
c~noDelay = "1.0"
syntax:
say condition("o")~code
c~close
call on notready name caught
c~noDelay = 0
say c~noDelay c~description
srv~close
exit
caught: return
::requires "oosockets.cls"
```

```output
1
88.927
0 NOTREADY:closed
```

r[oosockets.options.keepalive]
`keepAlive` is `SO_KEEPALIVE`, set to `0` or `1` exactly (`SYNTAX 88.927`).
`keepAliveIdle`, `keepAliveInterval` and `keepAliveCount` are `TCP_KEEPIDLE`,
`TCP_KEEPINTVL` and `TCP_KEEPCNT`, positive whole numbers (`88.905`): each is
`.nil` until it is set, through the attribute or `option`, and then what was
set, also after `close`.

r[oosockets.options.buffers]
`receiveBufferSize` and `sendBufferSize` are `SO_RCVBUF` and `SO_SNDBUF`,
set to a positive whole number (`SYNTAX 88.905`); they read `0` once the
socket is closed. The connections a server accepts start with its sizes.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
srv~receiveBufferSize = 100000
c = .TCPSocket~new("127.0.0.1", srv~localPort)
s = srv~accept
say (s~receiveBufferSize >= 100000) (c~keepAliveCount == .nil)
c~keepAlive = 1; c~keepAliveCount = 3
say c~keepAlive c~keepAliveCount
call try 'c~sendBufferSize = 0'
call try 'c~keepAliveIdle = -1'
c~close
say c~receiveBufferSize
call try 'c~receiveBufferSize = 4096'
s~close; srv~close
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
1 1
1 3
88.905
88.905
0
48.3
```

r[oosockets.options.linger.attribute]
`linger` is `.nil`, the default, or a number of seconds more than 0
(`SYNTAX 88.917` otherwise). It may be set on a closed socket too, since it
changes nothing of the system's.

r[oosockets.options.linger.wait]
With `linger` set, `close` sends what was kept, tells the peer that nothing
more comes, and then waits, as long as `linger` at most, for the peer to close
its end, dropping what it still sends. The socket is closed for every other
call from the start of that wait, which ends the reads and writes waiting on
it. When the peer closes its end, `close` returns `READY:`. When the time runs
out first, or the wait fails, the socket is closed as without `linger`, and
`close` raises `NOTREADY` and returns `NOTREADY:TIMEOUT` or the failure's
`ERROR:` string. A `HALT` during the wait closes the socket.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
s = srv~accept
c~linger = 0.3
call on notready name caught
say c~close c~linger
c = .TCPSocket~new("127.0.0.1", srv~localPort)
t = srv~accept
c~linger = 5
t~close
say c~close
s~close; srv~close
exit
caught: return
::requires "oosockets.cls"
```

```output
NOTREADY:TIMEOUT 0.3
READY:
```

## Deviations

r[oosockets.options.deviation.229]
`SO_LINGER` takes seconds with a fraction, as `linger` does, so that the value
it reads after `linger` was set to a fraction can be set again. ooRexx takes
only whole seconds there and raises `SYNTAX 88.917`, so that the example below
prints `88.917` (Deviation 229).

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
c~linger = 0.5
signal on syntax
say c~option("SO_LINGER", c~option("SO_LINGER")) c~linger
signal done
syntax: say condition("o")~code
done: c~close; srv~close
::requires "oosockets.cls"
```

```output
1 0.5 0.5
```

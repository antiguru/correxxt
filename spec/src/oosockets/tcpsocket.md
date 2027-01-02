---
element: "TCPSocket"
kind: class
---

# TCPSocket

A `TCPSocket` of [the ooSockets package](index.md) is one end of a TCP
connection, and a stream: what one end writes, the other reads, in order. A
program makes one by connecting to a server with `new`, and a
[`TCPServerSocket`](tcpserversocket.md) makes one for each connection it
accepts. The class is a subclass of `InputOutputStream`, so that a socket can
be read and written with the methods every stream has. The examples connect to
a server on the machine itself, on a port the system chooses.

## Connecting

r[oosockets.tcpsocket.new]
`new(host, port [, connectTimeout] [, localAddress] [, localPort])` connects
to the port of the host and returns the connected socket. The host is an
address or a name, as [the hosts rule](r:oosockets.index.hosts) has them, or a
collection of addresses and names; the port is a whole number from 0 to 65535
or a service name. The host and the port are required (`93.901` for fewer
arguments, `93.903` for an omitted host or port), and arguments past the local
port raise `93.902`. A host or a port that is the null string raises
`SYNTAX 88.908`, and an empty collection, or one with an item that is not a
string of an address or a name, `SYNTAX 88.917`. `connectTimeout` limits all
that `new` does, the lookups included ([the limit
rule](r:oosockets.index.timeouts.limit)); where it runs out, `new` raises
`SYNTAX 48.3` with `timed out`. `localAddress`, an address or a name that
stands for its first address, and `localPort`, a whole number from 0 to 65535
(`SYNTAX 88.903` or `88.907` otherwise), say where the connection is made
from; omitted, `""`, `.nil` or `0`, the system chooses.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
s = .TCPSocket~new("127.0.0.1", srv~localPort, 5)
say s~class~id s~remoteAddress (s~remotePort = srv~localPort)
s~close
srv~close
::requires "oosockets.cls"
```

```output
TCPSOCKET 127.0.0.1 1
```

r[oosockets.tcpsocket.new.attempts]
A host with several addresses is connected to as RFC 8305 says: the addresses
of one host are tried alternating between IPv6 and IPv4, starting with the
family of the first; a collection's are tried in its order, each item's in the
resolver's order. An attempt that has neither succeeded nor failed after 250
milliseconds lets the next address be tried beside it, and one that fails lets
the next be tried at once; the first connection made is the socket's, and the
other attempts are dropped. The names of a collection are looked up together,
and the attempts start as their addresses come. With a local port, one attempt
is under way at a time, since only one can use the port: an attempt that has
had its 250 milliseconds is given up for the next address, and the last
address has all the time left. Where the last fails, the addresses given up
are tried again, one at a time in the same order, each with an even share of
the time left and the last with all of it. With a local address, only the
addresses of its family are tried.

r[oosockets.tcpsocket.new.error]
Where `connectTimeout` runs out first, `new` raises `SYNTAX 48.3` with `timed
out`, whatever the attempts before met. Where every attempt fails before, it
raises `SYNTAX 48.3` for the attempt that got furthest: a refusal or a reset by the peer before a timeout, a timeout before
any other failure, and among failures of one kind the first. Its
[`ADDITIONAL`](r:oosockets.index.errors.additional) names the hosts and the
port as given. A collection none of whose names is found raises the lookup
failure of its first name, and one with addresses none of which is of the
local address's family `EAFNOSUPPORT`.

```rexx
/* Reserve the TCP port without listening on it. */
held = SockSocket("AF_INET", "SOCK_STREAM", 0)
a.family = "AF_INET"; a.addr = "127.0.0.1"; a.port = 0
if SockBind(held, "a.") \= 0 then exit 1
if SockGetSockName(held, "a.") \= 0 | a.port = 0 then exit 1
port = a.port
signal on syntax
s = .TCPSocket~new("127.0.0.1", port)
syntax:
c = condition("o")
say c~code (c~additional[1] = "connection refused (127.0.0.1, port" port")")
say c~additional[2]
call SockClose held
::requires "rxsock" library
::requires "oosockets.cls"
```

```output
48.3 1
ECONNREFUSED
```

r[oosockets.tcpsocket.new.self]
A socket that would be connected to its own address and port, which TCP allows
when a port the system chose for the attempt is the port connected to, is not
connected: the attempt fails as refused.

## Strings and addresses

r[oosockets.tcpsocket.string]
`string` returns the host and the port of the connection, as
[the endpoint form](r:oosockets.index.addresses.shown) shows them: for a
socket made by `new`, the host as given where it was one string, else the
address connected to, and the port as a number; for a socket a server
accepted, the peer's address and port. It does not change when the socket is
closed.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
port = srv~localPort
s = .TCPSocket~new("localhost", port)
say s~string = "localhost:"port
t = .TCPSocket~new(.array~of("127.0.0.1"), " "port" ")
say t~string = "127.0.0.1:"port
s~close; t~close
say s~string = "localhost:"port
srv~close
::requires "oosockets.cls"
```

```output
1
1
1
```

r[oosockets.tcpsocket.addresses]
`localAddress` and `remoteAddress` return this end's and the peer's address,
as [the addresses rule](r:oosockets.index.addresses.shown) shows them, and
`localPort` and `remotePort` their ports. Once the socket is closed, the
addresses are the null string and the ports `0`.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
s = .TCPSocket~new("127.0.0.1", srv~localPort)
a = srv~accept
say s~localAddress (s~localPort = a~remotePort) (a~localPort = srv~localPort)
s~close
say "["s~localAddress"]" s~localPort "["s~remoteAddress"]" s~remotePort
a~close; srv~close
::requires "oosockets.cls"
```

```output
127.0.0.1 1 1
[] 0 [] 0
```

## Reading

r[oosockets.tcpsocket.linein]
`lineIn` returns the next line, waiting until it has come: the bytes up to a
line feed, without it and without a carriage return before it. The last line
of the stream, without a line feed after it, is a line too. At the end of the
stream it returns the null string and raises `NOTREADY` (`NOTREADY:EOF`). The
first argument, a position, raises `SYNTAX 93.958`; the second, a count of
lines, may be 0, which returns the null string without reading, or 1, and any
other count raises `SYNTAX 93.914`.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
s = srv~accept
c~charOut("one" || "0a"x || "two" || "0d0a"x || "0a"x || "three")
c~close
say s~lineIn
say s~lineIn
say "["s~lineIn"]"
say s~lineIn
say "["s~lineIn"]" s~description
s~close; srv~close
::requires "oosockets.cls"
```

```output
one
two
[]
three
[] NOTREADY:EOF
```

r[oosockets.tcpsocket.charin]
`charIn([position] [, length])` returns the next `length` bytes, 1 if
omitted, waiting until they have all come; 0 returns the null string at once.
At the end of the stream it returns those that came and raises `NOTREADY`. A
position raises `SYNTAX 93.958`, and a length that is not zero or a positive
whole number `SYNTAX 93.906`.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
s = srv~accept
c~charOut("abc")
c~close
say s~charIn(, 2)
signal on notready
say s~charIn(, 5)
notready:
say condition("c") s~description
s~close; c~close; srv~close
::requires "oosockets.cls"
```

```output
ab
NOTREADY NOTREADY:EOF
```

r[oosockets.tcpsocket.read]
`read([max])` returns the bytes that have come, at most `max` of them (65536
if omitted), waiting only until there is one; what has come since the bytes
already taken in counts too ([the rule
below](r:oosockets.tcpsocket.read.more)). At the end of the stream it
returns the null string and raises `NOTREADY`. A `max` that is not a positive
whole number raises `SYNTAX 93.907`.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
s = srv~accept
c~lineOut("hello")
say s~read~length
say try(s, 0) try(s, "x")
s~close; c~close; srv~close
exit
try: procedure
  use arg socket, value
  signal on syntax
  return socket~read(value)
syntax: return condition("o")~code
::requires "oosockets.cls"
```

```output
7
93.907 93.907
```

r[oosockets.tcpsocket.peek]
`peek([max])` returns what `read` would, and leaves it to be read.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
s = srv~accept
c~charOut("abcdef")
say s~charIn(, 2)
say s~peek(2)
say s~charIn(, 3)
say s~read
say s~charIn(, 0)"|"
s~close; c~close; srv~close
::requires "oosockets.cls"
```

```output
ab
cd
cde
f
|
```

r[oosockets.tcpsocket.chars]
`chars` returns the count of bytes that have come and not been read; where
none have, 1 while the stream has not ended and 0 once it has. It does not
wait. While a read waits in another activity it counts the bytes that came
before that read and it has not taken, and returns 1 where there are none,
what comes then being that read's; once the socket is closed it returns 0 until
that read ends. `lines` returns 1 where `chars` would return more than 0, and
0 otherwise; its option argument is taken and has no effect.

r[oosockets.tcpsocket.available]
`available` returns the count of bytes that have come and not been read, 0
where none have. It does not wait, and returns 0 while a read waits in another
activity.

r[oosockets.tcpsocket.private]
`TCPSocket` has the private methods `enterRead` and `leaveRead`, with which a
subclass holds the socket's reads as a read under way would, and lets them go.
Each takes one argument, the object that holds the reads, the same in both;
what they do otherwise is unspecified.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
s = srv~accept
say s~chars s~lines s~available
c~charOut("abc")
call syssleep 0.2
say s~chars s~lines s~available
c~close
say s~charIn(, 3) s~chars s~lines s~available
s~close; srv~close
::requires "oosockets.cls"
```

```output
1 1 0
3 1 3
abc 0 0 0
```

r[oosockets.tcpsocket.shutdowninput]
`shutdownInput` ends the reading of the socket: every read from then on is at
the end of the stream, what had come and had not been read is dropped, and
what comes later is too. A read that waits in another activity ends as at the
end of the stream, and a `readable` waiting to read there returns `.true`. It
returns 0; on a closed socket it raises `NOTREADY`
(`NOTREADY:closed`) and returns 1.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
s = srv~accept
c~lineOut("dropped")
call syssleep 0.2
say s~shutdownInput
call on notready name caught
say "["s~lineIn"]" s~description s~chars
c~lineOut("x")
say s~lineIn"|"
exit
caught: return
::requires "oosockets.cls"
```

```output
0
[] NOTREADY:EOF 0
|
```

## Writing

r[oosockets.tcpsocket.lineout]
`lineOut(string)` writes the string and the line end, waiting until the
system has taken them, and returns 0. Without an argument it writes nothing
and returns 0. `say([string])` writes the string, the null string if omitted,
and the line end. A failure raises `NOTREADY` and returns 1.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
s = srv~accept
say c~lineOut("one") c~lineOut c~say c~say("two")
c~close
say s~lineIn"|"s~lineIn"|"s~lineIn"|"
s~close; c~close; srv~close
::requires "oosockets.cls"
```

```output
0 0 0 0
one||two|
```

r[oosockets.tcpsocket.charout]
`charOut(string)` writes the string as it is and returns 0, or, where the
write fails, the count of the string's bytes that were not written, with
`NOTREADY`. Without a string it writes nothing and returns 0. A position
raises `SYNTAX 93.958`.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
s = srv~accept
say c~charOut("ab") c~charOut c~charOut("")
signal on syntax
c~charOut("x", 1)
syntax:
say condition("o")~code
c~close
say s~charIn(, 10)
s~close; c~close; srv~close
::requires "oosockets.cls"
```

```output
0 0 0
93.958
ab
```

r[oosockets.tcpsocket.lineend]
`lineEnd` is the line end `lineOut` and `say` write after the line, the
carriage return and line feed `"0d0a"x` at first. Any string may be set,
`.nil` and the null string for none.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
s = srv~accept
say c~lineEnd~c2x
c~lineOut("one")
c~lineEnd = "0a"x
c~say("two")
c~lineEnd = "|"
say c~lineOut("three") c~charOut("four")
c~close
say s~charIn(, 100)~c2x
s~close; srv~close
::requires "oosockets.cls"
```

```output
0D0A
0 0
6F6E650D0A74776F0A74687265657C666F7572
```

r[oosockets.tcpsocket.bufferoutput]
`bufferOutput` says whether writes are kept: set to `.true`, the writes are
kept until 65536 bytes are, set to a positive whole number until that many
are, and kept bytes are sent by a write that does not fit, by `flush`, by
`close` and `shutdownOutput`, and by a read that has to wait for the peer. A
read already waiting when bytes are kept does not send them. While another
activity's write is under way or waiting, or a read is sending what was kept, a
write is not kept but waits its turn, so kept bytes never go out before an
earlier write. Set to `.false`, which it
is at first, what was kept is sent and writes are sent at once again. It
returns `.true` or `.false`. Another value, `.nil` as well, raises `SYNTAX
88.917` ([the rule below](r:oosockets.tcpsocket.bufferoutput.nil)).

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
s = srv~accept
say c~bufferOutput
c~bufferOutput = .true
c~lineOut("kept")
say s~readable(0.2)
c~bufferOutput = .false
say s~lineIn c~bufferOutput
signal on syntax
c~bufferOutput = "yes"
syntax:
say condition("o")~code
s~close; c~close; srv~close
::requires "oosockets.cls"
```

```output
0
0
kept 0
88.917
```

r[oosockets.tcpsocket.bufferoutput.halt]
A halt that ends a write, a `flush`, a `shutdownOutput` or a `close` while
writes are kept loses none of the bytes: those not sent yet, the halted
write's own among them, are kept as before, and go out later in their order,
each once. A `close` halted before what was kept has gone leaves the socket
open, and `bufferOutput` halted while it is set to `.false` stays as it was.
Without a buffer, the bytes a halted write has not sent are dropped, and how
many have been sent is not specified.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
s = srv~accept
c~sendBufferSize = 20000
s~receiveBufferSize = 20000
c~bufferOutput = 300000
c~charOut(copies("k", 299900))
m = .Other~new~start("send", c)
call sysSleep 0.3
m~halt
say m~result c~bufferOutput
m = .Other~new~start("count", s)
c~charOut("z")
say c~close
say m~result
srv~close
::class Other
::method send
  use arg c
  signal on halt
  c~charOut(copies("w", 1000))
  return "written"
halt:
  return "halted"
::method count
  use arg s
  got = .mutableBuffer~new
  call on notready
  do until piece == ""
    piece = s~charIn(, 65536)
    got~append(piece)
  end
  return got~countStr("k") got~countStr("w") got~string~right(1)
notready:
  return
::requires "oosockets.cls"
```

```output
halted 1
READY:
299900 1000 z
```

r[oosockets.tcpsocket.flush]
`flush` sends what `bufferOutput` kept and returns `READY:`, or the
description of the failure with `NOTREADY`.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
s = srv~accept
c~bufferOutput = 100
say c~bufferOutput
c~lineOut("kept")
say s~readable(0.2)
say c~flush
say s~lineIn
s~close; c~close; srv~close
::requires "oosockets.cls"
```

```output
1
0
READY:
kept
```

r[oosockets.tcpsocket.shutdownoutput]
`shutdownOutput` sends what was kept, then tells the peer that nothing more
comes: the peer reads to the end of the stream, and this end may go on
reading. It returns 0; on a closed socket it raises `NOTREADY` and returns 1.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
s = srv~accept
c~lineOut("question")
say c~shutdownOutput
say s~lineIn
say "["s~lineIn"]" s~state
s~lineOut("answer")
say c~lineIn
s~close; c~close; srv~close
::requires "oosockets.cls"
```

```output
0
question
[] NOTREADY
answer
```

## Timeouts and activities

r[oosockets.tcpsocket.readtimeout]
`readTimeout` limits each read's wait ([the timeout
rule](r:oosockets.index.timeouts.argument)); where it runs out, the read
returns `""` and raises `NOTREADY` (`NOTREADY:TIMEOUT`), and the bytes that
came are kept for the next read. A write's wait is limited by `writeTimeout`
instead. It
returns the value as it was set, `.nil` at first.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
s = srv~accept
say s~readTimeout
s~readTimeout = 0.2
c~charOut("par")
say "["s~lineIn"]" s~description
c~lineOut("tial")
say s~lineIn s~description
s~close; c~close; srv~close
::requires "oosockets.cls"
```

```output
The NIL object
[] NOTREADY:TIMEOUT
partial READY:
```

r[oosockets.tcpsocket.writetimeout]
`writeTimeout` limits each write's wait for the system to take the bytes, the
writes of `flush`, `shutdownOutput` and `close` included; where it runs out,
the write raises `NOTREADY` (`NOTREADY:TIMEOUT`), and the bytes not taken are
dropped.

r[oosockets.tcpsocket.activities.order]
One activity may read a socket while another writes to it. The reads of one
socket are made one at a time, and so are its writes: a read that comes while
another waits waits for it, and they are made in the order they came.

r[oosockets.tcpsocket.readable]
`readable([timeout] [, mode])` returns `.true` when the socket is ready, and
`.false` when the timeout runs out first, waiting at most that long (`.nil`, as
long as it takes). With mode `R`, the default, ready is when a read would not
wait, with `L` when a `lineIn` would not, and with `W` when a write would not.
A closed socket, or one at the end of its stream, is ready. It is
[`Network~select`](r:oosockets.network.select) of the socket alone, and so
sends what was kept first, and the socket is not ready to read while a read
waits in another activity. The mode is a word of which the first letter is `R`,
`L` or `W`, in either case (`SYNTAX 88.916` otherwise), as [the select
rule](r:oosockets.network.select.mode) has it.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
s = srv~accept
say s~readable(0) s~readable(0, "w")
c~charOut("no end")
say s~readable(5) s~readable(0.2, "L")
c~close
say s~readable(5, "L")
s~close; srv~close
::requires "oosockets.cls"
```

```output
0 1
1 0
1
```

## State and NOTREADY

r[oosockets.tcpsocket.notready]
A read or a write that cannot be made raises the `NOTREADY` condition and
returns what a stream returns then. The condition's description is the
socket's `string`, and its `ADDITIONAL` the socket.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
s = srv~accept
c~close
call on notready name caught
got = s~lineIn
s~close; srv~close
exit
caught:
say (condition("d") = s~string) (condition("o")~additional == s)
return
::requires "oosockets.cls"
```

```output
1 1
```

r[oosockets.tcpsocket.description]
`description` returns the state the last read or write left: `READY:` where
it succeeded; `NOTREADY:EOF` at the end of the stream; `NOTREADY:TIMEOUT`
where a timeout ran out; `NOTREADY:closed` where a read, a write,
`shutdownInput` or `shutdownOutput` found the socket closed by this program,
at the end of its stream too, or where a read or write was waiting when
another activity closed it;
`ERROR:` then the error's name, a
blank and what failed, where the connection failed; and `UNKNOWN:` once the
socket is closed. `state` returns the word before the colon.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
s = srv~accept
c~close
call on notready name caught
got = s~lineIn
say s~description s~state
s~close
say s~description s~state
say s~lineOut("x") s~description
say "["s~lineIn"]" s~description
srv~close
exit
caught: return
::requires "oosockets.cls"
```

```output
NOTREADY:EOF NOTREADY
UNKNOWN: UNKNOWN
1 NOTREADY:closed
[] NOTREADY:closed
```

r[oosockets.tcpsocket.failure]
`failure` returns why the last read, write or `close` that raised `NOTREADY`
could not go on, as a new `Array` of the six items a `SYNTAX` condition's
`ADDITIONAL` has ([the items rule](r:oosockets.index.errors.additional)),
about the host and port the socket's `string` shows; it returns `.nil` where
none has raised `NOTREADY`. A read or write that succeeds afterwards does not
change it, and neither does `close`. At the end of the stream the name is
`EOF`, and on a socket this program closed `EBADF`, both with the number `0`,
no text and the kind `CLOSED`; after a timeout the name is `ETIMEDOUT` and the
kind `TIMEOUT`; where the connection failed, the items are its failure's,
those of TLS included ([the failures rule](r:oosockets.tlssocket.failures)).
It takes no argument; one raises `SYNTAX 93.902`.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
s = srv~accept
say (c~failure == .nil)
c~readTimeout = 0.2
call on notready name caught
c~lineIn
call show
s~lineOut("hi")
say c~lineIn c~description
call show
s~close
c~lineIn
call show
c~close
c~lineIn
call show
srv~close
exit
caught: return
show:
  f = c~failure
  say f~items f[2] f[3] "["f[4]"]" f[5] f[6]
  return
::requires "oosockets.cls"
```

```output
1
6 ETIMEDOUT 0 [] SOCKET TIMEOUT
hi READY:
6 ETIMEDOUT 0 [] SOCKET TIMEOUT
6 EOF 0 [] SOCKET CLOSED
6 EBADF 0 [] SOCKET CLOSED
```

## Closing

r[oosockets.tcpsocket.close]
`close` sends what was kept, then closes the socket and returns `READY:`. If
what was kept cannot be sent, the socket is closed all the same, and `close`
raises `NOTREADY` and returns the description of the failure. Closing a closed
socket returns `READY:` and does nothing. On a closed socket a read returns
what an ended stream would: what had come before the close and had not been
read, which `chars` and `available` count, and then the null string with
`NOTREADY` (`NOTREADY:closed`). Of what the system still holds at the close,
on a socket without TLS, the closed socket keeps at most 1 MiB beyond what
had already been taken in, so `available` before the close can count more
than is kept. A write fails with `NOTREADY` (`NOTREADY:closed`).

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
s = srv~accept
c~bufferOutput = .true
c~lineOut("sent by close")
say c~close c~close
say s~lineIn
s~close; c~close; srv~close
::requires "oosockets.cls"
```

```output
READY: READY:
sent by close
```

r[oosockets.tcpsocket.close.unread]
`close` drops what had come and was not read, and the peer sees the end of the
stream, `NOTREADY:EOF`, not a reset. Only `abort` resets the connection.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
s = srv~accept
c~lineOut("never read")
call syssleep 0.3
say s~close
call on notready name caught
say "["c~read"]" c~description
c~close; srv~close
exit
caught: return
::requires "oosockets.cls"
```

```output
READY:
[] NOTREADY:EOF
```

r[oosockets.tcpsocket.close.others]
`close` does not wait for a read or a write that waits in another activity: it
closes the socket, and that read or write ends with `NOTREADY`
(`NOTREADY:closed`; [the description
rule](r:oosockets.tcpsocket.close.others.description)). `abort` ends them the
same way. A write ended so answers as one that failed: a
`charOut` the count of its bytes not written, a `lineOut`, `say` or
`shutdownOutput` 1, and a `flush` or a `close` `NOTREADY:closed`, the bytes
not sent being dropped.

r[oosockets.tcpsocket.close.others.description]
A read or a write that waits while another activity closes the socket, by
`close`, a `close` that lingers, or `abort`, ends with `NOTREADY` and the
description `NOTREADY:closed`.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
s = srv~accept
m = .Reader~new~start("read", s)
call SysSleep 0.3
s~close
say m~result
c~close; srv~close
::class Reader
::method read
  use arg s
  do
    s~lineIn
  catch notready
    return s~description
  end
  return "read a line"
::requires "oosockets.cls"
```

```output
NOTREADY:closed
```

r[oosockets.tcpsocket.abort]
`abort` closes the socket without sending what was kept, and so that the peer
learns of it as of a failure: its next read or write fails as reset. It
returns `READY:`, on a closed socket as well.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
s = srv~accept
say c~abort c~state
call on notready name caught
say "["s~lineIn"]" s~description
s~close; srv~close
exit
caught: return
::requires "oosockets.cls"
```

```output
READY: UNKNOWN
[] ERROR:ECONNRESET connection reset by peer
```

## Arguments

r[oosockets.tcpsocket.arguments]
A method whose description here takes no arguments raises `SYNTAX 93.902`
when given one ([the rule below](r:oosockets.tcpsocket.noargs)). `position`
raises `SYNTAX 93.963`, as for a transient
stream.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
s = srv~accept
do name over "shutdownInput", "lineEnd", "readTimeout"
  say name try(c, name, 1)
end
say try(c, "position", 1)
s~close; c~close; srv~close
exit
try: procedure
  use arg socket, name, value
  signal on syntax
  socket~send(name, value)
  return "no error"
syntax: return condition("o")~code
::requires "oosockets.cls"
```

```output
shutdownInput 93.902
lineEnd 93.902
readTimeout 93.902
93.963
```

## Without TLS

r[oosockets.tcpsocket.plain]
A connection without TLS answers the TLS methods as having none: `secure`
returns `.false`; `protocol`, `cipher`, `applicationProtocol` and
`serverName` the null string; `peerCertificate` `.nil`; and
`peerCertificates` and `acceptedIssuers` a new empty array.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
say c~secure "["c~protocol || c~cipher || c~applicationProtocol || c~serverName"]"
say c~peerCertificate c~peerCertificates~items c~acceptedIssuers~items
c~close; srv~close
::requires "oosockets.cls"
```

```output
0 []
The NIL object 0 0
```

## Arguments, bufferOutput and read

r[oosockets.tcpsocket.noargs]
A method of the package that takes no arguments, such as `close`, `flush`,
`description` or `localAddress`, raises `SYNTAX 93.902` when given one, on
every class of the package.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
signal on syntax
say c~flush(1)
syntax: say condition("o")~code
c~close; srv~close
::requires "oosockets.cls"
```

```output
93.902
```

r[oosockets.tcpsocket.bufferoutput.nil]
Setting `bufferOutput` to `.nil` raises `SYNTAX 88.917`.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
signal on syntax
c~bufferOutput = .nil
syntax: say condition("o")~code
c~close; srv~close
::requires "oosockets.cls"
```

```output
88.917
```

r[oosockets.tcpsocket.read.more]
`read` takes, besides the bytes already taken in, what has come since, as far
as it goes without waiting.

```rexx
srv = .TCPServerSocket~new(0, "127.0.0.1")
c = .TCPSocket~new("127.0.0.1", srv~localPort)
s = srv~accept
c~charOut("12345")
say s~readable(5) s~charIn(, 3)
c~charOut("67")
call SysSleep 0.2
say s~read
c~close; s~close; srv~close
::requires "oosockets.cls"
```

```output
1 123
4567
```

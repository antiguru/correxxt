---
element: "StreamSocket"
kind: class
---

# StreamSocket

A `StreamSocket` is an `InputOutputStream` over a stream socket of [the rxsock
library](index.md): a program reads and writes it with the methods of a stream,
and the bytes go over the connection. The class is not preloaded. A program
makes it available with `::requires "streamsocket.cls"`, which also makes the
`Socket` and `InetAddress` classes of `socket.cls` available, and both files are
part of every installation.

## Making a stream

r[rxsock.streamsocket.new]
`new` takes either one argument, a `Socket`, or a host, a port and an optional
buffer size. Made from a `Socket` that is connected, the stream is open on that
connection: its `state` is `READY` and what it writes goes to the peer. Made
from a host and a port, the stream makes a socket of its own that is not
connected yet, though its `state` is already `READY`; `open` connects that
socket to the host and port and answers `READY:`.
Made from a `Socket` that has no peer, `new` raises `SYNTAX 97.1`, and made from
one argument that is not a `Socket`, it raises `SYNTAX 93.914`. A buffer size that
is not a whole number, or is negative, raises `SYNTAX 93.923`.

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
call make '127.0.0.1', port, 0
call make '127.0.0.1', port, -1
call make '127.0.0.1', port, 'many'
exit
make: procedure
  signal on syntax
  s = .StreamSocket~sendWith('new', arg(1, 'A'))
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
7
hello
READY READY:
1
97.1
93.914
made
93.923
93.923
```

## Writing

r[rxsock.streamsocket.write]
`lineOut(string)` sends `string` followed by a carriage return and a line feed,
and `say(string)` does the same, though its string is required;
`charOut(string)` sends `string` alone. Each sends all of the string, one send
after another, and `lineOut` and `charOut` answer the number of characters sent,
the line end of `lineOut` included, once it has gone, which makes the stream
`READY`. `lineOut` with no string sends the line end alone and answers `2`, and
`charOut` of the null string sends nothing and answers `0`. A send that fails
makes the stream `NOTREADY` with the socket's `errno` in its `description`;
`lineOut` and `charOut` then answer the number of characters sent before it
failed, fewer than were asked for, and both raise `NOTREADY`, with an `ADDITIONAL` that is an Array holding
the string `Socket`. `say` answers nothing and raises nothing. A stream that has
been closed is not opened again, so a write after `close` fails with the `errno`
`9`.

```rexx
srv = .Socket~new
call check srv~bind(.InetAddress~new('127.0.0.1', 0)), srv~listen(1)
cli = .Socket~new
call check cli~connect(srv~getSockName)
conn = srv~accept
s = .StreamSocket~new(cli)
say s~lineOut('abc') s~charOut('xy') s~charOut('') s~lineOut()
s~say('z')
say s~state s~description
say conn~recv(100)~changestr('0d0a'x, '|')
call on notready
say s~close
say s~lineOut('more') s~charOut('more') s~state s~description
s~say('more')
call try "s~say()"
say conn~close srv~close
exit
notready: say 'NOTREADY' condition('a')~items condition('a')[1]
  return
check: return
try: procedure expose s
  signal on syntax
  interpret arg(1)
  say 'answered'
  return
syntax: say condition('o')~code
  return
::requires "streamsocket.cls"
```

```output
5 2 0 2
READY READY:
abc|xy|z|
READY:
0 0 NOTREADY NOTREADY: 9
NOTREADY 1 Socket
NOTREADY 1 Socket
93.901
0 0
```

## Reading

r[rxsock.streamsocket.read]
`lineIn` answers the next line of what has arrived, waiting for more while no
line end has come. A line ends at a line feed, and a carriage return just before
it is not part of the line. `charIn(, length)` answers the next `length`
characters, one when `length` is omitted, waiting until that many have come; it
answers carriage returns and line feeds as they are. When the connection has
ended, what is left is the last line, a carriage return at its end left out.
After that, `lineIn` answers the null string, and `charIn` answers what has
come, which may be fewer characters than `length` or none; either of them then
makes the stream `NOTREADY` and raises `NOTREADY` as a failed write does. A
count of `0` for `lineIn` and a `length` of `0` for `charIn` answer the null
string. A count above `1` raises `SYNTAX 93.908`, and a negative `length` raises
`SYNTAX 93.906`; what a negative count and a `length` that is not a whole number
do is unspecified.

```rexx
srv = .Socket~new
call check srv~bind(.InetAddress~new('127.0.0.1', 0)), srv~listen(2)
cli = .Socket~new
call check cli~connect(srv~getSockName)
conn = srv~accept
s = .StreamSocket~new(cli)
data = 'one' || '0d0a'x || 'two' || '0a'x || 'abcdef' || '0d0a'x
call check conn~send(data || 'tail' || '0d'x)
call on notready
say s~lineIn s~lineIn s~charIn(, 3) s~charIn
say '['s~charIn(, 0)']' '['s~lineIn(, 0)']' s~lineIn s~state
call check conn~close
say s~lineIn
say '['s~lineIn']' s~state
call try "s~lineIn(, 2)"
call try "s~charIn(, -1)"
u = .StreamSocket~new('127.0.0.1', srv~getSockName~port)
say u~chars '['u~charIn(, 0)']' u~chars
peer = srv~accept
call check peer~send('a' || '0d0a'x || 'b')
call check peer~close
say u~charIn(, 5)~c2x
say s~close u~close srv~close
exit
notready: say 'NOTREADY'
  return
check: return
try: procedure expose s
  signal on syntax
  interpret 'x =' arg(1)
  say 'answered' x
  return
syntax: say condition('o')~code
  return
::requires "streamsocket.cls"
```

```output
one two abc d
[] [] ef READY
tail
[] NOTREADY
NOTREADY
93.908
93.906
0 [] 1
610D0A62
NOTREADY
READY: READY: 0
```

## Opening

r[rxsock.streamsocket.open]
A stream made from a host and a port connects at `open`, or at the first read or
write, which opens it first; until then `chars` and `lines` answer `0`, and once
it is open they answer `1`. Where the connection fails, `open` answers
`NOTREADY:` followed by the socket's `errno`, and the stream is `NOTREADY` with
that `description`. A write on a stream that cannot be opened sends nothing and answers `0`, a read
answers the null string, and none of them raises `NOTREADY`.

```rexx
srv = .Socket~new
call check srv~bind(.InetAddress~new('127.0.0.1', 0)), srv~listen(1)
port = srv~getSockName~port
t = .StreamSocket~new('127.0.0.1', port)
say t~chars t~lines t~lineOut('hi') t~chars t~lines
conn = srv~accept
say conn~recv(100)~changestr('0d0a'x, '|')
idle = .Socket~new
call check idle~bind(.InetAddress~new('127.0.0.1', 0))
call on notready
f = .StreamSocket~new('127.0.0.1', idle~getSockName~port)
say f~open
say f~state f~description
say f~lineOut('x') f~charOut('abc') '['f~lineIn']' '['f~charIn(, 2)']'
f~say('x')
say t~close f~close conn~close idle~close srv~close
exit
notready: say 'NOTREADY'
  return
check: return
::requires "streamsocket.cls"
```

```output
0 0 4 1 1
hi|
NOTREADY: ECONNREFUSED
NOTREADY NOTREADY: ECONNREFUSED
0 0 [] []
READY: READY: 0 0 0
```

## State and closing

r[rxsock.streamsocket.state]
`state` answers `READY`, `NOTREADY` or `ERROR`, and `description` answers the
state and a colon, followed after a failure by the socket's `errno`. `string`
answers the host and the port joined by a colon: the peer's address and port for
a stream made from a `Socket`, and the host and port as given for one made from
them. `close` closes the socket of an open stream and answers `READY:`, as it
does for a stream never opened; where closing the socket fails, as it does for a
stream already closed, the stream is `ERROR` and `close` answers its
`description`. `arrayIn`, `arrayOut` and `position` raise `SYNTAX 93.963`.

```rexx
srv = .Socket~new
call check srv~bind(.InetAddress~new('127.0.0.1', 0)), srv~listen(1)
port = srv~getSockName~port
cli = .Socket~new
call check cli~connect(.InetAddress~new('127.0.0.1', port))
conn = srv~accept
s = .StreamSocket~new(cli)
parse value s~string with host ':' p
say host (p = port)
t = .StreamSocket~new('localhost', 80)
say t~string t~close t~state t~description
call try "s~arrayIn"
call try "s~arrayOut(.array~of('x'))"
call try "s~position"
say s~close s~state
say s~close s~state s~description
say conn~close srv~close
exit
check: return
try: procedure expose s
  signal on syntax
  interpret 'x =' arg(1)
  say 'answered' x
  return
syntax: say condition('o')~code
  return
::requires "streamsocket.cls"
```

```output
127.0.0.1 1
localhost:80 READY: READY READY:
93.963
93.963
93.963
READY: READY
ERROR: 9 ERROR ERROR: 9
0 0
```

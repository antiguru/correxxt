---
element: "UnixSocket"
kind: class
---

# UnixSocket and UnixServerSocket

A `UnixSocket` of [the ooSockets package](index.md) is one end of a connection
between two programs on the same machine, which meet at a path of the file
system instead of an address and a port; a `UnixServerSocket` listens on the
path. A `UnixSocket` is a [`TCPSocket`](tcpsocket.md) and does what one does,
as a stream, with timeouts, `NOTREADY` and the waits; a `UnixServerSocket` is
a [`TCPServerSocket`](tcpserversocket.md) whose `accept` returns a
`UnixSocket`. Where the system has no Unix domain sockets, `new` of either
class raises `SYNTAX 48.3` with `Unix domain sockets are not supported on this
system`. The example makes its file in the directory `TMPDIR` names.

## The server

r[oosockets.unixsocket.server.new]
`UnixServerSocket~new(path [, replace] [, backlog])` makes a socket's file at
the path, absolute or relative to the current directory, listens on it, and
returns the server. A path is taken from the current directory as
[QUALIFY](r:bif.qualify.relative) takes a name, the directory `DIRECTORY`
answers; the file made, removed and connected to is the one so named, and
the path's length is that of the name so made. Where a socket's file is at the path already, it raises
`SYNTAX 48.3` with `EADDRINUSE`, unless `replace` is `.true`: the file is
removed then, and this server takes the path. Any other file at the path
raises `SYNTAX 48.3` with `EEXIST` and `file exists and is not a socket`,
whatever `replace` is, and stays. `replace` must be `.true` or `.false`
(`SYNTAX 88.927`), and `backlog` is as for a
[`TCPServerSocket`](r:oosockets.tcpserversocket.new). A path that is the null
string raises `SYNTAX 88.908`.

```rexx
p = value("TMPDIR",, "ENVIRONMENT")
if p == "" then p = "/tmp"
p = p"/spec-unix-" || random(1, 99999) || ".sock"
srv = .UnixServerSocket~new(p)
say try(p, .false) try(p, "yes")
other = .UnixServerSocket~new(p, .true)
other~close
srv~close
call lineOut p, "data"; call lineOut p
say try(p, .true) sysFileExists(p)
call sysFileDelete p
exit
try: procedure
  use arg path, replace
  signal on syntax
  .UnixServerSocket~new(path, replace)~close
  return "made"
syntax: return condition("o")~code condition("o")~additional[2]
::requires "oosockets.cls"
```

```output
48.3 EADDRINUSE 88.927 yes
48.3 EEXIST 1
```

r[oosockets.unixsocket.server.close]
`close` stops listening and removes the file at the path, where it is still
the one the server made: a server that took the path over keeps its file.

```rexx
p = value("TMPDIR",, "ENVIRONMENT")
if p == "" then p = "/tmp"
p = p"/spec-unix-" || random(1, 99999) || ".sock"
first = .UnixServerSocket~new(p)
second = .UnixServerSocket~new(p, .true)
first~close
say sysFileExists(p)
second~close
say sysFileExists(p)
::requires "oosockets.cls"
```

```output
1
0
```

r[oosockets.unixsocket.server.end]
A server the program does not close removes its file, as `close` does, when
its object goes, and at the latest when the program ends; only a program that
is killed leaves the file behind.

r[oosockets.unixsocket.server.names]
The server's `path` is the path as given, and its `localAddress` too;
`localPort` is 0, and `string` is `a UnixServerSocket on`, a blank and the
path.

```rexx
p = value("TMPDIR",, "ENVIRONMENT")
if p == "" then p = "/tmp"
p = p"/spec-unix-" || random(1, 99999) || ".sock"
srv = .UnixServerSocket~new(p)
say (srv~path = p) (srv~localAddress = p) srv~localPort (srv~string = "a UnixServerSocket on" p)
srv~close
::requires "oosockets.cls"
```

```output
1 1 0 1
```

## The client

r[oosockets.unixsocket.new]
`UnixSocket~new(path [, connectTimeout])` connects to the server listening on
the path, taken from the current directory as the server's is, and returns
the connected socket. The path is required (`93.901`),
and the null string raises `SYNTAX 88.908`. `connectTimeout` is as for
[`TCPSocket~new`](r:oosockets.tcpsocket.new).

```rexx
p = value("TMPDIR",, "ENVIRONMENT")
if p == "" then p = "/tmp"
p = p"/spec-unix-" || random(1, 99999) || ".sock"
srv = .UnixServerSocket~new(p)
c = .UnixSocket~new(p, 5)
s = srv~accept
say s~class~id s~isA(.TCPSocket)
c~lineOut("hello")
say s~lineIn
c~close; s~close; srv~close
::requires "oosockets.cls"
```

```output
UNIXSOCKET 1
hello
```

r[oosockets.unixsocket.new.errors]
A connection that cannot be made raises `SYNTAX 48.3`, naming the path: with
nothing at the path `no such file`, with the error name `ENOENT`; with a file
and no server listening on it, a refusal; with a path longer than the system
takes, `path too long:` and how long a path may be, with the error name
`ENAMETOOLONG`, for a server's path as well.

```rexx
p = value("TMPDIR",, "ENVIRONMENT")
if p == "" then p = "/tmp"
p = p"/spec-unix-" || random(1, 99999) || ".sock"
signal on syntax
c = .UnixSocket~new(p)
syntax:
c = condition("o")
say c~code c~additional[2] (c~additional[1] = "no such file ("p")")
::requires "oosockets.cls"
```

```output
48.3 ENOENT 1
```

r[oosockets.unixsocket.new.full]
A server whose queue of connections waiting for `accept` is full refuses the
client at once, with `ECONNREFUSED`. Where the system reports a full queue
apart from a socket file with no server, as Linux does, the description is
`connection refused (the server's queue is full)`. macOS refuses both in the
same way, and there the description is that of any refused connection.

r[oosockets.unixsocket.names]
A `UnixSocket`'s `path` is its server's path. A client's `remoteAddress` and
the `localAddress` of a socket a server accepted are the path, and the other
end's address the null string; the ports are 0. `string` is the path.

```rexx
p = value("TMPDIR",, "ENVIRONMENT")
if p == "" then p = "/tmp"
p = p"/spec-unix-" || random(1, 99999) || ".sock"
srv = .UnixServerSocket~new(p)
c = .UnixSocket~new(p)
s = srv~accept
say (c~path = p) (s~path = p) (c~string = p) (c~remoteAddress = p) (s~localAddress = p)
say "["c~localAddress"]" "["s~remoteAddress"]" c~localPort c~remotePort s~remotePort
c~close; s~close; srv~close
::requires "oosockets.cls"
```

```output
1 1 1 1 1
[] [] 0 0 0
```

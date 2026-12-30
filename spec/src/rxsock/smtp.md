---
element: "smtp"
kind: class
deviations: [216, 219, 220, 314]
---

# smtpmsg and smtp

The classes of `smtp.cls` send mail over SMTP: an `smtpmsg` holds a message,
and an `smtp` holds one session with a mail server, over a
[`StreamSocket`](streamsocket.md). The classes are not preloaded. A program
makes them available with `::requires "smtp.cls"`, which also makes the classes
of `mime.cls`, `socket.cls` and `streamsocket.cls` available, and
the file is part of every installation. The examples that talk to a server run
one in the same program, as a method of a class of their own that continues
after REPLY, and print the name the client gives itself as `name`.

## A message

r[rxsock.smtp.message]
`.smtpmsg~new` takes no argument, and one raises `SYNTAX 93.902`. A message has
the attributes `from` and `subject`, which start as the null string, and a list
of recipients: `addRecipient` takes one argument, which is required, and appends
it, and `recipients` answers the list as an `Array`. Its `content` starts as the
null string; a program sets it to a `mimepart`, a `mimemultipart` or a string,
anything else raises `SYNTAX 93.948`, and reading it answers the `string` of
what was set.

```rexx
msg = .smtpmsg~new
say '['msg~from']' '['msg~subject']' msg~recipients~class~id msg~recipients~items '['msg~content']'
msg~addRecipient('<a@example.com>')
msg~addRecipient('<b@example.com>')
say msg~recipients~items msg~recipients[2]
msg~content = 'plain text'
say msg~content
part = .mimepart~new
part~addContent('hello')
msg~content = part
say msg~content~changestr('0d0a'x, '|')
call try "msg~content = .array~new"
call try "msg~addRecipient()"
call try ".smtpmsg~new(1)"
exit
try: procedure expose msg
  signal on syntax
  interpret arg(1)
  say 'done'
  return
syntax: say condition('o')~code
  return
::requires "smtp.cls"
```

```output
[] [] Array 0 []
2 <b@example.com>
plain text
MIME-Version: 1.0|Content-Type: text/plain||hello||
93.948
93.901
93.902
```

## A session

r[rxsock.smtp.new]
`.smtp~new` takes no argument, and one raises `SYNTAX 93.902`. A session has
the attributes `authid` and `password`, which start as the null string,
`cmdresponse`, which starts as an empty `Array`, `debug`, which starts as `0`,
`response`, which starts as the null string, and `smtperrno`, which starts as
the null string ([the deviation rule](r:rxsock.smtp.deviation.216)). What
assigning `response` does is unspecified. `localhost` answers the name of the
local host, as `SockGetHostName` answers it, and has no way to be set, so that
assigning it raises `SYNTAX 97.1` ([the deviation
rule](r:rxsock.smtp.deviation.219)). `send` given anything but an `smtpmsg`
raises `SYNTAX 93.948`, and `logoff` on a session that has never connected
raises `SYNTAX 97.1`.

```rexx
m = .smtp~new
say '['m~authid']' '['m~password']' m~cmdresponse~class~id m~cmdresponse~items m~debug
say '['m~response']'
call try "m~send('not a message')"
call try ".smtp~new(1)"
call try ".smtp~new~logoff"
exit
try: procedure expose m
  signal on syntax
  interpret arg(1)
  say 'done'
  return
syntax: say condition('o')~code
  return
::requires "smtp.cls"
```

```output
[] [] Array 0 0
[]
93.948
93.902
97.1
```

r[rxsock.smtp.connect]
`connect` takes the server as `host:port`, or as a host alone for port 25, then
an optional authid and an optional password; it sets `authid` and `password` to
them, and each one left out to the null string. Where the port is not a whole
number, or no connection to the server can be opened, it answers `-1` and sends
nothing. More than three arguments raise `SYNTAX 93.902`, and none raises
`SYNTAX 93.901`.

```rexx
m = .smtp~new
m~authid = 'user'; m~password = 'secret'
say m~connect('127.0.0.1:1', 'me') '['m~authid']['m~password']' m~cmdresponse~items
say m~connect('127.0.0.1:x') '['m~authid']['m~password']'
call try "m~connect()"
call try "m~connect('127.0.0.1', 'a', 'b', 'c')"
exit
try: procedure expose m
  signal on syntax
  interpret arg(1)
  say 'done'
  return
syntax: say condition('o')~code
  return
::requires "smtp.cls"
```

```output
-1 [me][] 0
-1 [][]
93.901
93.902
```

r[rxsock.smtp.session]
Once connected, `connect` reads the server's greeting, then sends `EHLO`, a
blank and a name for the local host ([the deviation
rule](r:rxsock.smtp.deviation.219)). Of the lines that `cmdresponse` then
holds, the greeting included, it takes the first that has `AUTH` as its fifth
to eighth characters; where that line has `LOGIN` anywhere after them, both in
capitals, it then sends `AUTH LOGIN`, the authid encoded in Base64 and the
password encoded in Base64, each after the server's reply to the one before;
it answers `0`. `send` then sends `MAIL FROM:` and the `from` of the message,
`RCPT TO:`, a blank and each recipient in turn, `DATA`, and then the message:
the line `From:`, a blank and the `from`; the line `To:`, a blank and the
first recipient, and each further recipient on a line of its own after four
blanks, every recipient but the last followed by a comma, and no such line
where there is no recipient; the line `Subject:`, a blank and the subject; the
`content`, with a line end after it; and a line `.`. Where the server's reply
to that line starts with `2`, `send` answers `0`. After each reply, `response`
holds what [the deviation rule](r:rxsock.smtp.deviation.220) says. Every
command and every line of every reply, the greeting included, is appended to
`cmdresponse`, but not the lines of the message. `smtperrno` is the code of
the reply to the last command that `connect` or `send` sent, so after `send`
it is the code the server answered to `DATA`. `logoff` sends `QUIT`, closes
the connection without checking the reply and answers `0`; it leaves
`smtperrno` as it was, and sets `authid`, `password`, `cmdresponse`, `debug`
and `response` back to how `new` left them.

```rexx
srv = .Socket~new
say srv~bind(.InetAddress~new('127.0.0.1', 0)) srv~listen(2)
port = srv~getSockName~port
fake = .fake~new(srv, .array~of('220 ready', '250-hi|250 AUTH PLAIN LOGIN', -
  '334 VXNlcm5hbWU6', '334 UGFzc3dvcmQ6', '235 ok', '250 ok', '250 ok', '250 ok', -
  '354 go', '250 queued'))
fake~serve
m = .smtp~new
say m~connect('127.0.0.1:'port, 'me@example.com', 'secret')
msg = .smtpmsg~new
msg~from = '<me@example.com>'
msg~subject = 'Hello'
msg~addRecipient('<a@example.com>')
msg~addRecipient('<b@example.com>')
part = .mimepart~new
part~addContent('Dear all,')
msg~content = part
say m~send(msg) m~smtperrno
do line over m~cmdresponse
  if line~word(1) == 'EHLO' then line = 'EHLO name'
  say 'client|'line
end
say m~logoff m~smtperrno m~cmdresponse~items '['m~authid']'
do line over fake~seen
  say 'server|'line
end
fake = .fake~new(srv, .array~of('220 AUTH LOGIN here', '250 hi', '334 a', '334 b', -
  '235 ok'))
fake~serve
say m~connect('127.0.0.1:'port, 'me', 'pw') m~logoff
say fake~seen~toString('L', ' / ')
fake = .fake~new(srv, .array~of('220 ready', '250-AUTH PLAIN|250 AUTH LOGIN'))
fake~serve
say m~connect('127.0.0.1:'port, 'me', 'pw') m~logoff
say fake~seen~toString('L', ' / ')
say srv~close
::requires "smtp.cls"
::class fake
::method init
  expose srv replies seen done
  use arg srv, replies
  seen = .array~new
  done = .false
::method serve
  expose srv replies seen done
  reply
  conn = .StreamSocket~new(srv~accept)
  call answer conn, replies[1]
  i = 1
  indata = .false
  do while replies~items > 1
    line = conn~lineIn
    if line == '' & conn~state \== 'READY' then leave
    if line~word(1) == 'EHLO' then line = 'EHLO name'
    seen~append(line)
    if indata & line \== '.' then iterate
    if line == 'QUIT' | i = replies~items then leave
    i = i + 1
    call answer conn, replies[i]
    indata = replies[i]~left(3) == '354'
  end
  conn~close
  done = .true
::method seen
  expose seen done
  guard on when done
  return seen
::routine answer
  use arg conn, text
  do while text \== ''
    parse var text line '|' text
    conn~lineOut(line)
  end
```

```output
0 0
0
0 354
client|220 ready
client|EHLO name
client|250-hi
client|250 AUTH PLAIN LOGIN
client|AUTH LOGIN
client|334 VXNlcm5hbWU6
client|bWVAZXhhbXBsZS5jb20=
client|334 UGFzc3dvcmQ6
client|c2VjcmV0
client|235 ok
client|MAIL FROM:<me@example.com>
client|250 ok
client|RCPT TO: <a@example.com>
client|250 ok
client|RCPT TO: <b@example.com>
client|250 ok
client|DATA
client|354 go
client|250 queued
0 354 0 []
server|EHLO name
server|AUTH LOGIN
server|bWVAZXhhbXBsZS5jb20=
server|c2VjcmV0
server|MAIL FROM:<me@example.com>
server|RCPT TO: <a@example.com>
server|RCPT TO: <b@example.com>
server|DATA
server|From: <me@example.com>
server|To: <a@example.com>,
server|    <b@example.com>
server|Subject: Hello
server|MIME-Version: 1.0
server|Content-Type: text/plain
server|
server|Dear all,
server|
server|
server|.
server|QUIT
0 0
EHLO name / AUTH LOGIN / bWU= / cHc= / QUIT
0 0
EHLO name / QUIT
0
```

r[rxsock.smtp.lines.deviation.314]
`send` raises `SYNTAX 88.940` and sends nothing where the `from`, a recipient
or the subject of the message has a carriage return or a line feed in it,
which would end its command or header line early. It sends the `content` as
lines: each carriage return, line feed or pair of them ends one, and a line
that starts with `.` is sent with a second `.` in front, as SMTP's `DATA`
needs, so that no line of the content ends the message. ooRexx r14436 sends all three as they
are, and the content as it is, so that a line end in them ends a command or a
header, and a line `.` in the content ends the message, after which the rest
of it is read as commands (Deviation 314).

```rexx
srv = .Socket~new
say srv~bind(.InetAddress~new('127.0.0.1', 0)) srv~listen(2)
port = srv~getSockName~port
fake = .fake~new(srv, .array~of('220 ready', '250 hi', '250 ok', '250 ok', -
  '354 go', '250 queued'))
fake~serve
m = .smtp~new
say m~connect('127.0.0.1:'port)
msg = .smtpmsg~new
msg~from = '<me@example.com>'
msg~subject = 'Hello' || '0d0a'x || 'Bcc: <x@example.com>'
msg~addRecipient('<a@example.com>')
signal on syntax name refused
say m~send(msg)
refused: say 'refused' condition('o')~code
msg~subject = 'Hello'
msg~content = 'one' || '0d0a'x || '.' || '0a'x || '.x' || '0d'x || 'MAIL FROM:<x@example.com>'
say m~send(msg)
say m~logoff
do line over fake~seen
  say 'server|'line
end
say srv~close
::requires "smtp.cls"
::class fake
::method init
  expose srv replies seen done
  use arg srv, replies
  seen = .array~new
  done = .false
::method serve
  expose srv replies seen done
  reply
  conn = .StreamSocket~new(srv~accept)
  call answer conn, replies[1]
  i = 1
  indata = .false
  do while replies~items > 1
    line = conn~lineIn
    if line == '' & conn~state \== 'READY' then leave
    if line~word(1) == 'EHLO' then line = 'EHLO name'
    seen~append(line)
    if indata & line \== '.' then iterate
    if line == 'QUIT' | i = replies~items then leave
    i = i + 1
    call answer conn, replies[i]
    indata = replies[i]~left(3) == '354'
  end
  conn~close
  done = .true
::method seen
  expose seen done
  guard on when done
  return seen
::routine answer
  use arg conn, text
  do while text \== ''
    parse var text line '|' text
    conn~lineOut(line)
  end
```

```output
0 0
0
refused 88.940
0
0
server|EHLO name
server|MAIL FROM:<me@example.com>
server|RCPT TO: <a@example.com>
server|DATA
server|From: <me@example.com>
server|To: <a@example.com>
server|Subject: Hello
server|one
server|..
server|..x
server|MAIL FROM:<x@example.com>
server|.
server|QUIT
0
```

r[rxsock.smtp.refused]
`connect` and `send` check the first digit of each reply: `2` for the reply to
`EHLO`, `MAIL FROM`, `RCPT TO` and the password, and for the reply to the
message, and `3` for the reply to `AUTH LOGIN`, the authid and `DATA`. At the
first reply that does not have it they stop and answer `-1`, without sending
the rest. `smtperrno` is then the code of that reply, but where the server
refuses the message after its `.` line, `smtperrno` stays the code it answered
to `DATA`. The code of the greeting is not checked. Where `debug` is set to
anything but `0`, `connect` and `send` may write lines to standard output, and
how many they write and what the lines say are unspecified.

```rexx
srv = .Socket~new
say srv~bind(.InetAddress~new('127.0.0.1', 0)) srv~listen(5)
port = srv~getSockName~port
fake = .fake~new(srv, .array~of('220 ready', '250-hi|250 SIZE 1000', '250 ok', '550 no such user'))
fake~serve
m = .smtp~new
msg = .smtpmsg~new
msg~from = '<me@example.com>'
msg~addRecipient('<nobody@example.com>')
msg~addRecipient('<a@example.com>')
say m~connect('127.0.0.1:'port, 'me', 'secret')
say m~send(msg) m~smtperrno
say m~logoff
do line over fake~seen
  say 'server|'line
end
fake = .fake~new(srv, .array~of('220 ready', '250 hi', '250 ok', '250 ok', '250 ok', -
  '354 go', '554 rejected'))
fake~serve
say m~connect('127.0.0.1:'port)
say m~send(msg) m~smtperrno
say m~logoff
say fake~seen~lastItem
fake = .fake~new(srv, .array~of('220 ready', '500 what'))
fake~serve
say m~connect('127.0.0.1:'port) m~smtperrno
m~debug = 1
say m~logoff m~debug
fake = .fake~new(srv, .array~of('220 ready', '250 AUTH LOGIN', '334 a', '334 b', '535 bad'))
fake~serve
say m~connect('127.0.0.1:'port, 'me', 'pw') m~smtperrno
say m~logoff
fake = .fake~new(srv, .array~of('554 busy', '250 hi', '250 ok', '354 go', '250 queued'))
fake~serve
say m~connect('127.0.0.1:'port) m~smtperrno
msg = .smtpmsg~new
msg~from = '<me@example.com>'
msg~subject = 'Hi'
msg~content = 'text'
say m~send(msg) m~smtperrno
say m~logoff
say fake~seen~toString('L', ' / ')
say srv~close
::requires "smtp.cls"
::class fake
::method init
  expose srv replies seen done
  use arg srv, replies
  seen = .array~new
  done = .false
::method serve
  expose srv replies seen done
  reply
  conn = .StreamSocket~new(srv~accept)
  call answer conn, replies[1]
  i = 1
  indata = .false
  do while replies~items > 1
    line = conn~lineIn
    if line == '' & conn~state \== 'READY' then leave
    if line~word(1) == 'EHLO' then line = 'EHLO name'
    seen~append(line)
    if indata & line \== '.' then iterate
    if line == 'QUIT' | i = replies~items then leave
    i = i + 1
    call answer conn, replies[i]
    indata = replies[i]~left(3) == '354'
  end
  conn~close
  done = .true
::method seen
  expose seen done
  guard on when done
  return seen
::routine answer
  use arg conn, text
  do while text \== ''
    parse var text line '|' text
    conn~lineOut(line)
  end
```

```output
0 0
0
-1 550
0
server|EHLO name
server|MAIL FROM:<me@example.com>
server|RCPT TO: <nobody@example.com>
server|QUIT
0
-1 354
0
QUIT
-1 500
0 0
-1 535
0
0 250
0 354
0
EHLO name / MAIL FROM:<me@example.com> / DATA / From: <me@example.com> / Subject: Hi / text / . / QUIT
0
```

## Deviations

r[rxsock.smtp.deviation.216]
`smtperrno` is the null string from `.smtp~new` until `connect` or `send` has
had a reply to a command. ooRexx leaves it unset, so that it answers its own
name, and prints `[SMTPERRNO]` in the example below (Deviation
216).

```rexx
m = .smtp~new
say '['m~smtperrno']'
::requires "smtp.cls"
```

```output
[]
```

r[rxsock.smtp.deviation.219]
`localhost` answers the local host's name as `SockGetHostName` answers it, and
`connect` sends that name after `EHLO`, as the rxsock book says. ooRexx
answers a `HostInfo` for `127.0.0.1`, sends its name, and takes an assignment,
after which `connect` raises `SYNTAX 97.1`; it prints `0` and `done` in the
example below (Deviation 219).

```rexx
m = .smtp~new
say m~localhost == .Socket~gethostname
signal on syntax
m~localhost = 'here'
say 'done'
exit
syntax: say condition('o')~code
::requires "smtp.cls"
```

```output
1
97.1
```

r[rxsock.smtp.deviation.220]
After each reply that `connect` or `send` reads to a command, and to the
message, `response` holds that reply, as the rxsock book says that it holds
the parsed response to the last command: for a reply of one line, the line
from its fifth character on, the text after the code and the character that
follows it; for a reply of more than one line, what it holds is unspecified.
ooRexx leaves it the null string after `connect` and sets it to an empty
`Array` in `send`, whose string is the null string too, so that it prints
`0 []` after both in the example below (Deviation 220).

```rexx
srv = .Socket~new
say srv~bind(.InetAddress~new('127.0.0.1', 0)) srv~listen(2)
port = srv~getSockName~port
fake = .fake~new(srv, .array~of('220 ready', '250 hello there', '250 ok', -
  '250 ok', '354 go', '250 queued as 5'))
fake~serve
m = .smtp~new
say m~connect('127.0.0.1:'port) '['m~response']'
msg = .smtpmsg~new
msg~from = '<me@example.com>'
msg~addRecipient('<a@example.com>')
say m~send(msg) '['m~response']'
say m~logoff '['m~response']'
say srv~close
::requires "smtp.cls"
::class fake
::method init
  expose srv replies seen done
  use arg srv, replies
  seen = .array~new
  done = .false
::method serve
  expose srv replies seen done
  reply
  conn = .StreamSocket~new(srv~accept)
  call answer conn, replies[1]
  i = 1
  indata = .false
  do while replies~items > 1
    line = conn~lineIn
    if line == '' & conn~state \== 'READY' then leave
    if line~word(1) == 'EHLO' then line = 'EHLO name'
    seen~append(line)
    if indata & line \== '.' then iterate
    if line == 'QUIT' | i = replies~items then leave
    i = i + 1
    call answer conn, replies[i]
    indata = replies[i]~left(3) == '354'
  end
  conn~close
  done = .true
::method seen
  expose seen done
  guard on when done
  return seen
::routine answer
  use arg conn, text
  do while text \== ''
    parse var text line '|' text
    conn~lineOut(line)
  end
```

```output
0 0
0 [hello there]
0 [queued as 5]
0 []
0
```

---
element: STREAM
kind: builtin
syntax: "STREAM(name [, operation [, command]])"
ansi: "9.7.8"
rexxref: "Functions > Built-in Functions > STREAM"
deviations: [49, 55, 56, 57, 59, 79, 80, 100, 167, 168, 171, 255, 265, 272, 275, 280, 287, 302]
---

# STREAM

STREAM asks a [stream](r:bif.index.stream.name) for its state, describes the
state, or carries out a command on the stream: opening and closing it,
moving its positions, and asking about the file behind it. The other stream
builtins open a stream when they need it, and the program that needs nothing
STREAM offers does not call it.

> **Note.** What a command answers about the host, a size or a time or a
> handle, is the host's. The examples here read back the file they make, and
> check the shape of an answer where its value belongs to the host.

## Arguments

r[bif.stream.args]
`name` is a [string](r:conv.string.null) that names the stream, and is
required: it must be neither omitted nor null. `operation` is a string that
chooses what STREAM does, and `command` is a string, the command that the
operation `C` carries out. STREAM is not a [String
method](r:class.string.builtins). It takes three arguments at the most, by the
[call rules](r:bif.index.call.too-many), and an omitted `name` raises `SYNTAX
40.5`. A null `name` raises `SYNTAX 40.27`; an `operation` that is [none of
those of the next rule](r:bif.stream.operation) raises `SYNTAX 40.904`; a
`command` that is missing for the operation `C` raises `SYNTAX 40.3`, and a
`command` given for any other operation raises `SYNTAX 40.4`. A call that fails
more than one of these checks raises the error of one of them, as [the
precedence rule](r:conv.error.precedence) says.

```rexx
f = 'spec-stream-args.tmp'
do e over "stream()", "stream(,'s')", "stream('','s')", "stream(f,'x')",,
          "stream(f,'c')", "stream(f,'s','close')", "stream(f,'d','close')",,
          "stream(f,'c','close','x')", "stream(f,,'close')",,
          "stream(f,'c','query exists')"
  say left(e, 28) '=>' try(e)
end
exit
try: signal on syntax name oops
  interpret 'r =' arg(1)
  return 'no error'
oops: return condition('o')~code
```

```output
stream()                     => 40.3
stream(,'s')                 => 40.5
stream('','s')               => 40.27
stream(f,'x')                => 40.904
stream(f,'c')                => 40.3
stream(f,'s','close')        => 40.4
stream(f,'d','close')        => 40.4
stream(f,'c','close','x')    => 40.4
stream(f,,'close')           => 40.4
stream(f,'c','query exists') => no error
```

r[bif.stream.operation]
The operation is `S` for the state of the stream, `D` for its description and
`C` for a command, and it is the first character of `operation`, in either
case, that decides: the characters after it are ignored. An omitted
`operation` is `S`.

```rexx
f = 'spec-stream-op.tmp'
say stream(f) stream(f, ) stream(f, 'S') stream(f, 'state') stream(f, 'Sxyz')
say '['stream(f, 'D')']' '['stream(f, 'description')']' '['stream(f, 'c', 'query exists')']'
```

```output
UNKNOWN UNKNOWN UNKNOWN UNKNOWN UNKNOWN
[UNKNOWN:] [UNKNOWN:] []
```

## State and description

r[bif.stream.state]
The state of a stream is one of four words. `UNKNOWN` is the state of a stream
that is not open. `READY` is that of an open stream whose last operation went
as asked. `NOTREADY` is that of an open stream whose last read or write could
not do all it was asked to, at the end of the data for example. `ERROR` is
that of a stream whose last read or write failed, such as a read of a name
that could not be opened, or a write to a stream that was opened for reading
only. The state belongs to the one stream: an operation on another changes
nothing in it.

```rexx
a = 'spec-stream-state-a.tmp'
b = 'spec-stream-state-b.tmp'
call sysfiledelete a
call sysfiledelete b
say stream(a) stream(b)
call charout a, 'xy'
call charout b, 'pq'
say stream(a) stream(b)
x = charin(a, 1, 5)
say stream(a) stream(b)
x = charin(b, 1, 1)
say stream(a) stream(b)
say stream('spec-stream-state-none.tmp', 'c', 'open read')
x = charin('spec-stream-state-none.tmp')
say stream('spec-stream-state-none.tmp')
call charout a
call charout b
call sysfiledelete a
call sysfiledelete b
```

```output
UNKNOWN UNKNOWN
READY READY
NOTREADY READY
NOTREADY READY
ERROR:2
ERROR
```

> **Note.** The number after `ERROR:` is the host's number for the failure. It
> is 2 where a file does not exist, on a Unix-like system. The
> [next rule](r:bif.stream.description) gives the form.

r[bif.stream.change]
Opening a stream, and every read, write, and `SEEK` or `POSITION` that
succeeds, leave it `READY`, or `NOTREADY` when a read or write could not do it
all, and a read or write that fails leaves `ERROR`. `CLOSE` leaves it
`UNKNOWN`. `FLUSH` and `QUERY` leave the state as it was.

```rexx
f = 'spec-stream-change.tmp'
call sysfiledelete f
call charout f, 'abc'
x = charin(f, 1, 9)
say stream(f) stream(f, 'c', 'query size') stream(f) stream(f, 'c', 'flush') stream(f)
say stream(f, 'c', 'seek 2') stream(f)
x = charin(f, 1, 1)
say stream(f) stream(f, 'c', 'close') stream(f)
call sysfiledelete f
```

```output
NOTREADY 3 NOTREADY READY: NOTREADY
2 READY
READY READY: UNKNOWN
```

r[bif.stream.description]
The description of a stream is its state, a colon, and more information about
the state when there is any. `READY:` and `UNKNOWN:` have none. A stream whose
last read stopped at the end of the data is `NOTREADY:EOF`. A stream in the
`ERROR` state has the host's number for the failure, and may have words
after it; in the examples that follow the number is not shown.

```rexx
f = 'spec-stream-desc.tmp'
call sysfiledelete f
say stream(f, 'd')
call charout f, 'ab'
say stream(f, 'd')
x = charin(f, 1, 5)
say stream(f, 'd')
call charout f
say stream(f, 'c', 'open read')
x = charout(f, 'q')
d = stream(f, 'd')
say left(d, 6) datatype(substr(d, 7, 2), 'W')
call charout f
x = charin('spec-stream-desc-none.tmp')
d = stream('spec-stream-desc-none.tmp', 'd')
say left(d, 6) datatype(substr(d, 7, 1), 'W')
call sysfiledelete f
```

```output
UNKNOWN:
READY:
NOTREADY:EOF
READY:
ERROR: 1
ERROR: 1
```

r[bif.stream.windows.errors]
On Windows the number after `ERROR:` is the C library's number for the
failure, as on a Unix-like system, and not Windows's own: a name whose file
or directory does not exist is `ERROR:2`, and a write to a stream that was
opened for reading only, or an open of a file that another process holds
without sharing it, is `ERROR:13`. A name whose full path is longer than
259 characters fails as a path that does not exist, `ERROR:2`, where it
can't be opened. The words after the number are the C library's text for it,
such as `No such file or directory` and `Permission denied`.

r[bif.stream.description.end]
A read that finds nothing at the end of the data leaves the stream `NOTREADY`
with the description `NOTREADY:EOF`: a `CHARIN` of nothing, and a `LINEIN` of a
text stream or of a record stream.

```rexx
f = 'spec-stream-description-end.tmp'
call sysfiledelete f
call charout f, 'ab'
call charout f
x = charin(f, 1, 2)
say stream(f, 'd')
x = charin(f, , 1)
say stream(f, 'd')
x = linein(f, 1)
say stream(f, 'd')
x = linein(f)
say stream(f, 'd')
call stream f, 'c', 'close'
call stream f, 'c', 'open read binary reclength 1'
x = linein(f) || linein(f)
say x stream(f, 'd')
x = linein(f)
say '[' || x || ']' stream(f, 'd')
call stream f, 'c', 'close'
call sysfiledelete f
```

```output
READY:
NOTREADY:EOF
READY:
NOTREADY:EOF
ab READY:
[] NOTREADY:EOF
```

## Commands

r[bif.stream.command]
With the operation `C`, STREAM carries out `command`, which begins with a
word that names the command: `OPEN`, `CLOSE`, `FLUSH`, `SEEK`, `POSITION`
or `QUERY`. The word may be in any case, and may be shortened to any of its
leading letters down to the first. The words of a command are separated by
[whitespace](r:conv.string.whitespace), the blank and the horizontal tab, and
a command may begin and end with whitespace. What is after the word is the command's
own, and the rules for each say what it is; a tab between the options of a
command is [Deviation 168](r:bif.stream.deviation.168). A later word that reads `OPEN` or
`CLOSE` does not make the command an OPEN or a CLOSE: a `QUERY` that has one
raises `SYNTAX 93.0` and leaves the stream open at its position. A first word
that no command begins with raises `SYNTAX 93.914`, and anything the
command does not take after it, `SYNTAX 93.0`. A `command` that is the null
string, or only whitespace, has no first word and closes the stream, as `CLOSE`
does: it answers `READY:` for a stream that was open and the null string for
one that was not.

```rexx
f = 'spec-stream-command.tmp'
call sysfiledelete f
call charout f, 'abc'
say stream(f, 'c', 'seek 2') stream(f, 'c', 'SEEK 2') stream(f, 'c', 's 2') stream(f, 'c', 'se 2')
say stream(f, 'c', 'seek' || '09'x || '3') stream(f, 'c', '09'x || 'q' || '09'x || 'size' || '09'x)
say stream(f, 'c', 'position 3') stream(f, 'c', 'p 3') stream(f, 'c', 'f') stream(f, 'c', 'q size')
signal on syntax name a
say stream(f, 'c', 'seeker 2')
a: say condition('o')~code
signal on syntax name b
say stream(f, 'c', 'flush now')
b: say condition('o')~code
signal on syntax name c
say stream(f, 'c', 'frobnicate')
c: say condition('o')~code
call stream f, 'c', 'close'
call sysfiledelete f
```

```output
2 2 2 2
3 3
3 3 READY: 3
93.914
93.0
93.914
```

```rexx
f = 'spec-stream-emptycmd.tmp'
call sysfiledelete f
call charout f, 'abc'
call charout f
say stream(f, 'c', 'open') stream(f)
say '['stream(f, 'c', '')']' stream(f)
say '['stream(f, 'c', '   ')']' stream(f)
say stream(f, 'c', 'open') '['stream(f, 'c', '  ')']' stream(f)
call sysfiledelete f
```

```output
READY: READY
[READY:] UNKNOWN
[] UNKNOWN
READY: [READY:] UNKNOWN
```

```rexx
f = 'spec-stream-command-first.tmp'
call sysfiledelete f
call charout f, 'abcdef'
call charout f
say stream(f, 'c', 'open read') charin(f, , 2)
signal on syntax name a
say stream(f, 'c', 'query position close')
a: say condition('o')~code stream(f) stream(f, 'c', 'query position read')
signal on syntax name b
say stream(f, 'c', 'query position read open')
b: say condition('o')~code stream(f) stream(f, 'c', 'query position read')
signal off syntax
say stream(f, 'c', 'cl') stream(f)
call sysfiledelete f
```

```output
READY: ab
93.0 READY 3
93.0 READY 3
READY: UNKNOWN
```

### OPEN

r[bif.stream.open.result]
`OPEN` opens the stream and answers `READY:`. If it cannot, it answers
`ERROR:` and the host's number for the failure, and raises
[NOTREADY](r:bif.index.stream.notready). A name that is a directory, or is in
a directory that does not exist, cannot be opened, and the stream is then not
open: its state is `UNKNOWN`. With no option the stream is opened for reading
and writing, and the `OPEN` of a file that does not allow both fails, where a
read alone would open it. [Opened for writing only](r:bif.stream.open.mode), a
file that allows writing and no reading is opened. A file that does not exist is created by `OPEN`,
unless it is opened for reading only. Opened for reading only, it creates
nothing and opens whatever is there by the name but a directory, a named pipe
(a FIFO) and a character device among them. What follows `OPEN` is a list of
options, [the next rules](r:bif.stream.open.mode) give them. The words
`SHARED`, `SHAREREAD`, `SHAREWRITE` and `NOBUFFER` are accepted, and what they
do is not specified, but that they keep no other stream from the file
([Deviation 302](r:bif.stream.deviation.302)); so are their shortenings as far as `SHARER`, `SHAREW` and
`NOB`. Any other word in the list raises `SYNTAX 93.0`, a shortening of
`SHARED` among them. So do two of `SHARED`, `SHAREREAD` and `SHAREWRITE`, and
`NOBUFFER` given twice.

```rexx
f = 'spec-stream-open.tmp'
call sysfiledelete f
n = 0
call on notready name nr
say stream(f, 'c', 'open read') (stream(f, 'c', 'query exists') == '')
say n
say stream(f, 'c', 'open') (stream(f, 'c', 'query exists') \== '')
say stream(f, 'c', 'close') stream(f, 'c', 'open nobuffer')
say stream(f, 'c', 'close')
say stream('.', 'c', 'open')
say n
say stream('spec-stream-nodir/x.tmp', 'c', 'open write')
say n
say stream('.') stream('spec-stream-nodir/x.tmp')
signal on syntax name a
say stream(f, 'c', 'open reading')
a: say condition('o')~code
call sysfiledelete f
exit
nr: n = n + 1
return
```

```output
ERROR:2 1
1
READY: 1
READY: READY:
READY:
ERROR:21
2
ERROR:2
3
UNKNOWN UNKNOWN
93.0
```

```rexx
f = 'spec-stream-open-fifo.tmp'
address system 'rm -f' f '; mkfifo' f
address system '(sleep 0.3; printf "one\n") >' f '&'
say stream('/dev/null', 'c', 'open read') stream('/dev/null', 'c', 'query streamtype') chars('/dev/null')
say stream(f, 'c', 'open read') linein(f)
say stream(f, 'c', 'close') stream('/dev/null', 'c', 'close')
address system 'rm -f' f
```

```output
READY: TRANSIENT 0
READY: one
READY: READY:
```

> **Note.** The numbers are those of a Unix-like system: 2 for a file that
> does not exist, and 21 for a directory. Another host may count differently.

r[bif.stream.open.mode]
The options of `OPEN` say what the stream is for and where it begins. `READ`
opens it for reading only, `WRITE` for writing only, and `BOTH`, which is the
default, for both. `APPEND` puts the write position after the last character,
which is where a stream that is open for writing and neither `APPEND` nor
`REPLACE` has it as well, and keeps it there: the write position cannot be
moved into the data that the file held when it was opened, by `SEEK` or by a
start or line that a write gives; see [Deviation
79](r:bif.stream.deviation.79). A position at the end of that data, or past
it, is allowed, but a write still goes after the last character. On a file
that the stream can only write, see [the next rule](r:bif.stream.open.write-only).
`REPLACE` empties the file and begins the write position at its start. An
option may be shortened as far as to `REA`, `W`, `BO`, `AP` and `REP`, and its
case does not matter. A word that is given twice, two of `READ`, `WRITE` and
`BOTH`, `READ` with `APPEND` or `REPLACE`, and `APPEND` with `REPLACE` raise
`SYNTAX 93.0`. A stream for reading only refuses a write: it fails, and the
state is `ERROR`.

```rexx
f = 'spec-stream-mode.tmp'
call sysfiledelete f
call charout f, 'abcdef'
call charout f
say stream(f, 'c', 'open write') stream(f, 'c', 'query position write')
say charout(f, 'X') stream(f, 'c', 'close') c2x(charin(f, 1, 100))
say stream(f, 'c', 'close')
say stream(f, 'c', 'open both replace') stream(f, 'c', 'query position write') stream(f, 'c', 'query size')
say charout(f, 'YZ') stream(f, 'c', 'close') charin(f, 1, 100)
say stream(f, 'c', 'close')
say stream(f, 'c', 'open read') charout(f, 'Q') left(stream(f, 'd'), 6) charin(f, 1, 1)
say stream(f, 'c', 'close')
say stream(f, 'c', 'open ap') stream(f, 'c', 'query position write') stream(f, 'c', 'close')
say stream(f, 'c', 'open bo rep') stream(f, 'c', 'query size') stream(f, 'c', 'close')
signal on syntax name a
say stream(f, 'c', 'open read replace')
a: say condition('o')~code
signal on syntax name b
say stream(f, 'c', 'open re')
b: say condition('o')~code
signal on syntax name c
say stream(f, 'c', 'open write read')
c: say condition('o')~code
call sysfiledelete f
```

```output
READY: 7
0 READY: 61626364656658
READY:
READY: 1 0
0 READY: YZ
READY:
READY: 1 ERROR: Y
READY:
READY: 3 READY:
READY: 0 READY:
93.0
93.0
93.0
```

```rexx
f = 'spec-stream-openmore.tmp'
call sysfiledelete f
call charout f, 'abcdef'
call charout f
call try "stream(f, 'c', 'open nobuffer nobuffer')"
call try "stream(f, 'c', 'open shared shared')"
call try "stream(f, 'c', 'open shared shareread')"
call try "stream(f, 'c', 'open sharewrite sharer')"
call try "stream(f, 'c', 'open read nobuffer shared')"
call try "stream(f, 'c', 'open both write')"
call try "stream(f, 'c', 'open both both')"
call try "stream(f, 'c', 'open write write')"
call try "stream(f, 'c', 'open read both')"
call try "stream(f, 'c', 'open write append')"
call try "stream(f, 'c', 'open both append')"
call try "stream(f, 'c', 'open write replace')"
call try "stream(f, 'c', 'open append append')"
call try "stream(f, 'c', 'open append replace')"
call try "stream(f, 'c', 'open replace append')"
call try "stream(f, 'c', 'open replace replace')"
call try "stream(f, 'c', 'open replace read')"
call try "stream(f, 'c', 'open append read')"
call try "stream(f, 'c', 'open  READ ')"
call try "stream(f, 'c', 'open 1')"
call try "stream(f, 'c', 'open readx')"
call try "stream(f, 'c', 'open b')"
call try "stream(f, 'c', 'open a')"
call try "stream(f, 'c', 'open repl')"
call try "stream(f, 'c', 'close')"
call sysfiledelete f
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say left(arg(1), 42) '=> [' || r || ']'
  return
bad: say left(arg(1), 42) '=>' condition('o')~code
  return
```

```output
stream(f, 'c', 'open nobuffer nobuffer')   => 93.0
stream(f, 'c', 'open shared shared')       => 93.0
stream(f, 'c', 'open shared shareread')    => 93.0
stream(f, 'c', 'open sharewrite sharer')   => 93.0
stream(f, 'c', 'open read nobuffer shared' => [READY:]
stream(f, 'c', 'open both write')          => 93.0
stream(f, 'c', 'open both both')           => 93.0
stream(f, 'c', 'open write write')         => 93.0
stream(f, 'c', 'open read both')           => 93.0
stream(f, 'c', 'open write append')        => [READY:]
stream(f, 'c', 'open both append')         => [READY:]
stream(f, 'c', 'open write replace')       => [READY:]
stream(f, 'c', 'open append append')       => 93.0
stream(f, 'c', 'open append replace')      => 93.0
stream(f, 'c', 'open replace append')      => 93.0
stream(f, 'c', 'open replace replace')     => 93.0
stream(f, 'c', 'open replace read')        => 93.0
stream(f, 'c', 'open append read')         => 93.0
stream(f, 'c', 'open  READ ')              => [READY:]
stream(f, 'c', 'open 1')                   => 93.0
stream(f, 'c', 'open readx')               => 93.0
stream(f, 'c', 'open b')                   => 93.0
stream(f, 'c', 'open a')                   => 93.0
stream(f, 'c', 'open repl')                => [READY:]
stream(f, 'c', 'close')                    => [READY:]
```

```rexx
f = 'spec-stream-openfail.tmp'
call sysfiledelete f
n = 0
call on notready name nr
say stream(f, 'c', 'open read') stream(f) n
say stream(f, 'c', 'open write') stream(f) (stream(f, 'c', 'query exists') \== '')
say stream(f, 'c', 'close') stream(f, 'c', 'open replace') stream(f, 'c', 'query size')
say stream(f, 'c', 'close')
say stream('.', 'c', 'open read') stream('.') n
call sysfiledelete f
exit
nr: n = n + 1
return
```

```output
ERROR:2 UNKNOWN 0
READY: READY 1
READY: READY: 0
READY:
ERROR:2 UNKNOWN 1
```

r[bif.stream.open.write-only]
A stream opened `WRITE` on a file that it can only write, and not read,
opens, and `APPEND` and `REPLACE` act on it as on any other file: `APPEND`
writes every line at the file's current end, after what another writer
appended since the stream was opened, and `REPLACE` empties the file.

```rexx
f = 'spec-stream-write-only.tmp'
call sysfiledelete f
call lineout f, 'one'
call lineout f
address system 'chmod 200' f
call stream f, 'c', 'open write append'
address system 'printf "two\n" >>' f
call lineout f, 'three'
call lineout f
address system 'chmod 600' f
say linein(f) linein(f) linein(f)
call stream f, 'c', 'close'
address system 'chmod 200' f
say stream(f, 'c', 'open write replace')
call lineout f, 'four'
call lineout f
address system 'chmod 600' f
say linein(f) lines(f)
call stream f, 'c', 'close'
call sysfiledelete f
```

```output
one two three
READY:
four 0
```

r[bif.stream.open.fifo]
An `OPEN` for reading alone of a FIFO waits until a writer has opened the FIFO,
as the system's open does, and then answers as for any other stream. The other
activities run while it waits, and a `CLOSE` or `OPEN` of the same stream object
by another of them waits for it, as it waits for any other `OPEN`. A halt of the
activity that comes once a writer has opened the FIFO is raised after the
`OPEN` has answered `READY:`, and one that comes before can end the wait
([Deviation 280](r:bif.stream.deviation.280)).

```rexx
f = 'spec-stream-fifo.tmp'
call sysfiledelete f
address system 'mkfifo' f
.environment~spec_fifo = f
reader = .fiforeader~new~start('read')
call syssleep 0.2
say 'the program runs on'
call lineout f, 'a line'
call lineout f
say reader~result
call sysfiledelete f
::class fiforeader
::method read
  answer = stream(.spec_fifo, 'c', 'open read')
  return answer linein(.spec_fifo)
```

```output
the program runs on
READY: a line
```

```rexx
f = 'spec-stream-fifo-halt.tmp'
.environment~spec_fifo = f
read = 0
do i = 1 to 5
  call sysfiledelete f
  address system 'mkfifo' f
  reader = .fifohalted~new~start('read')
  call syssleep 0.1
  writer = .stream~new(f)
  x = writer~open('write')
  reader~halt
  x = writer~lineout('line' i)
  x = writer~close
  if reader~result == 'READY: line' i then read += 1
end
say read 'of 5 read their line'
call sysfiledelete f
::class fifohalted
::method read
  call on halt
  s = .stream~new(.spec_fifo)
  answer = s~open('read')
  if answer == 'READY:' then return answer s~linein
  return answer
halt: return
```

```output
5 of 5 read their line
```

r[bif.stream.open.again]
`OPEN` of a stream that is open opens it afresh: the positions are those
of a stream just opened, the read position at the first character and the
write position after the last, and the state is `READY`. An `OPEN` that cannot
write what the program wrote to the stream before [fails](r:bif.stream.write.failed.close).

```rexx
f = 'spec-stream-again.tmp'
call sysfiledelete f
call charout f, 'abcdef'
x = charin(f, , 4)
say stream(f, 'c', 'query position read') stream(f, 'c', 'query position write')
say stream(f, 'c', 'open') stream(f, 'c', 'query position read') stream(f, 'c', 'query position write')
x = charin(f, , 9)
say stream(f)
say stream(f, 'c', 'open') stream(f)
call charout f
call sysfiledelete f
```

```output
5 7
READY: 1 7
NOTREADY
READY: READY
```

r[bif.stream.open.binary]
The option `BINARY RECLENGTH n` opens the stream as a stream of records of `n`
characters, `n` being 1 or more: its lines are not delimited by line ends but
are consecutive `n` characters, whatever they are. The words may be shortened
as far as to `BI` and `REC`. A line end in the data is data.
[LINEIN](r:bif.linein.result) answers a record, and the last record may be
short. [LINES](r:bif.lines.count) counts records.
[LINEOUT](r:bif.lineout.result) writes its string and then blanks up to the
end of the record that the write position is in, with no line end; a string
that is longer than the rest of that record raises `SYNTAX 93.0` and writes
nothing, and the stream stays `READY`. A record can be longer than what the
memory of the machine holds: when the file cannot take all of it, LINEOUT fails
as for any write that the system refuses, with NOTREADY and the state `ERROR`,
and what was written before that stays. `RECLENGTH` that does not come after
`BINARY`, an `n` that is not a whole number of 1 or more, `BINARY` or
`RECLENGTH` given twice, and `BINARY` with `REPLACE` and no `RECLENGTH` raise
`SYNTAX 93.0`; so does `RECLENGTH` with no `n` after it, and the stream is
`UNKNOWN` afterwards, as after any open that fails. The option `BINARY` without
`RECLENGTH` is not specified, except for the file that is missing or empty
([its rule](r:bif.stream.open.binary.failed)).

```rexx
f = 'spec-stream-binary.tmp'
call sysfiledelete f
call charout f, 'abcdefghij' || '0a'x || 'kl'
call charout f
say stream(f, 'c', 'open binary reclength 4')
say lines(f) lines(f, 'C') chars(f)
say '[' || linein(f) || ']' '[' || linein(f) || ']' c2x(linein(f)) lines(f, 'C')
say '[' || linein(f, 2) || ']' '[' || linein(f, 1) || ']'
call lineout f, 'XY', 2
say stream(f, 'c', 'close')
say c2x(charin(f, 1, 100))
call sysfiledelete f
```

```output
READY:
1 4 13
[abcd] [efgh] 696A0A6B 1
[efgh] [abcd]
READY:
6162636458592020696A0A6B6C
```

```rexx
f = 'spec-stream-binary2.tmp'
call sysfiledelete f
call charout f, 'ab'
call charout f
say stream(f, 'c', 'open binary reclength 4')
say lineout(f, '') lineout(f, 'xy')
signal on syntax name a
say lineout(f, 'abcde', 1)
a: say condition('o')~code stream(f)
say stream(f, 'c', 'close')
say '[' || translate(charin(f, 1, 100), '_', ' ') || ']'
call sysfiledelete f
```

```output
READY:
0 0
93.0 READY
READY:
[ab__xy__]
```

```rexx
f = 'spec-stream-openopts.tmp'
call sysfiledelete f
call charout f, 'abcdefghij'
call charout f
call try "stream(f, 'c', 'open binary reclength 4 read')"
call try "'['linein(f)']' '['linein(f)']' '['linein(f)']' lines(f)"
call try "stream(f, 'c', 'open bi rec 4')"
call try "stream(f, 'c', 'open binary reclength 0')"
call try "stream(f, 'c', 'open binary reclength x')"
call try "stream(f, 'c', 'open binary reclength 1.5')"
call try "stream(f, 'c', 'open reclength 4')"
call try "stream(f, 'c', 'open reclength 4 binary')"
call try "stream(f, 'c', 'open binary binary reclength 4')"
call try "stream(f, 'c', 'open binary reclength 4 reclength 5')"
call try "stream(f, 'c', 'open binary reclength 4 5')"
call try "stream(f, 'c', 'open binary reclength') stream(f)"
call try "stream(f, 'c', 'open binary reclength  ') stream(f)"
call try "stream(f, 'c', 'open binary reclength 4 reclength') stream(f)"
call try "stream(f, 'c', 'open replace binary')"
call try "stream(f, 'c', 'open binary replace reclength 3')"
call try "lineout(f, 'abc') stream(f, 'c', 'query size')"
call try "stream(f, 'c', 'close')"
call try "stream('spec-stream-openopts-none.tmp', 'c', 'open binary reclength 2') stream('spec-stream-openopts-none.tmp', 'c', 'query size')"
call try "stream('spec-stream-openopts-none.tmp', 'c', 'close')"
call sysfiledelete f
call sysfiledelete 'spec-stream-openopts-none.tmp'
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say left(arg(1), 62) '=> [' || r || ']'
  return
bad: say left(arg(1), 62) '=>' condition('o')~code
  return
```

```output
stream(f, 'c', 'open binary reclength 4 read')                 => [READY:]
'['linein(f)']' '['linein(f)']' '['linein(f)']' lines(f)       => [[abcd] [efgh] [ij] 0]
stream(f, 'c', 'open bi rec 4')                                => [READY:]
stream(f, 'c', 'open binary reclength 0')                      => 93.0
stream(f, 'c', 'open binary reclength x')                      => 93.0
stream(f, 'c', 'open binary reclength 1.5')                    => 93.0
stream(f, 'c', 'open reclength 4')                             => 93.0
stream(f, 'c', 'open reclength 4 binary')                      => 93.0
stream(f, 'c', 'open binary binary reclength 4')               => 93.0
stream(f, 'c', 'open binary reclength 4 reclength 5')          => 93.0
stream(f, 'c', 'open binary reclength 4 5')                    => 93.0
stream(f, 'c', 'open binary reclength') stream(f)              => 93.0
stream(f, 'c', 'open binary reclength  ') stream(f)            => 93.0
stream(f, 'c', 'open binary reclength 4 reclength') stream(f)  => 93.0
stream(f, 'c', 'open replace binary')                          => 93.0
stream(f, 'c', 'open binary replace reclength 3')              => [READY:]
lineout(f, 'abc') stream(f, 'c', 'query size')                 => [0 3]
stream(f, 'c', 'close')                                        => [READY:]
stream('spec-stream-openopts-none.tmp', 'c', 'open binary recl => [READY: 0]
stream('spec-stream-openopts-none.tmp', 'c', 'close')          => [READY:]
```

r[bif.stream.open.binary.failed]
When `open` with the option `BINARY` and no `RECLENGTH` raises `SYNTAX 93.0`,
as it does for a file that is missing and for one that is empty, the stream is
`UNKNOWN` afterwards, as after any open that fails.

```rexx
f = 'spec-stream-binary3-zq.tmp'
call sysfiledelete f
signal on syntax name a
say stream(f, 'c', 'open binary')
a: say 'missing' condition('o')~code stream(f)
call charout f
call charout f
s = .stream~new(f)
signal on syntax name b
say s~open('binary')
b: say 'empty' condition('o')~code s~state
signal off syntax
call sysfiledelete f
```

```output
missing 93.0 UNKNOWN
empty 93.0 UNKNOWN
```

## Closing and flushing

r[bif.stream.close]
`CLOSE` closes the stream and answers `READY:`; its state is then `UNKNOWN`.
The characters written are in the file, and the next use of the name
[opens the stream afresh](r:bif.index.stream.lifetime). A stream that is not
open has nothing to close, and the answer is the null string. A standard
stream is closed in the same way: `CLOSE` of the standard input, output or
error answers `READY:` and leaves its state `UNKNOWN`, and the next stream
builtin that reads from it, writes to it, counts what is left in it (CHARS
or LINES) or opens it opens it again on the same input or output, so that
later reads and writes carry on, as [the lifetime
rule](r:bif.index.stream.lifetime) says. A `QUERY` or a `FLUSH` leaves the
state as it was. A `CLOSE` that cannot write what the program wrote before
[says so](r:bif.stream.write.failed.close).

```rexx
f = 'spec-stream-close.tmp'
call sysfiledelete f
say '['stream(f, 'c', 'close')']' stream(f)
call charout f, 'abc'
say stream(f) stream(f, 'c', 'close') stream(f) '['stream(f, 'c', 'close')']'
say chars(f) charin(f, , 1)
call charout f
call sysfiledelete f
```

```output
[] UNKNOWN
READY READY: UNKNOWN []
3 a
```

```rexx
say stream('stdin', 'c', 'close') stream('stdin')
say '['linein()']' stream('stdin')
```

```output
READY: UNKNOWN
[] NOTREADY
```

r[bif.stream.write.failed]
An instance may hold characters that a program writes to a stream and write
them to the file later. When a write of them fails, as on a full disk or at a
limit for the size of files, the operation that made the write fails and raises
[NOTREADY](r:bif.index.stream.notready). A LINEOUT or CHAROUT then takes none of
its string, so the program can write it again: it answers 1, or the number of
characters in the string, and leaves the state `ERROR` with the host's number
for the failure. In a stream of records, blanks that are refused leave the write
position behind the part of the record that was taken. `FLUSH` answers `ERROR:`
and the host's number. The methods of [the class
`Stream`](r:class.stream.close) do the same.

r[bif.stream.write.failed.held]
What a write that fails has not written is still held, so the next operation
that has to write it writes it, or fails again.

r[bif.stream.write.failed.read]
A LINEIN or CHARIN, a LINES that counts the lines, a `SEEK`, and a LINEOUT or
CHAROUT that names a position need what is held in the file. While it cannot be
written they read nothing, move nothing and raise NOTREADY, and the state is
`NOTREADY`, or `ERROR` for a transient stream. LINEIN and CHARIN answer the null
string, LINES and `SEEK` 0, LINEOUT 1 and CHAROUT the number of characters in
its string. `QUERY POSITION` for the line of a write position answers `ERROR:`,
the host's number and its text, and raises NOTREADY too. CHARS and `QUERY SIZE`
count what is in the file and raise nothing.

r[bif.stream.write.failed.close]
An operation that closes a stream and cannot write what it holds closes it all
the same, and what was not written is lost. `CLOSE` answers `ERROR:` and the
host's number, LINEOUT given only a name answers 1, and CHAROUT given only a
name answers 0, the number of characters that it was given and did not write.
`OPEN` of a stream that is open answers `ERROR:` and the host's number, and does
not open the stream again. Each raises NOTREADY. The state of an instance is
`ERROR` until it is opened or closed again.

r[bif.stream.close.unasked]
A close that the program does not ask for raises nothing, whether or not what
was written reached the file: that of a stream that a method opened when the
method returns, that of an instance that the program can no longer reach, and
that of the streams still open when the program ends. A program that has to
know asks with `FLUSH` or `CLOSE`.

r[bif.stream.flush]
`FLUSH` answers `READY:`. A file can be asked about, or read back, by the
program through the stream functions as it is, whether `FLUSH` was used or
not, so that through the functions `FLUSH` has no other effect; a `Stream`
instance on the same file [may not see](r:class.stream.flush) what was
written before it.

```rexx
f = 'spec-stream-flush.tmp'
call sysfiledelete f
call charout f, 'abc'
say stream(f, 'c', 'flush') stream(f, 'c', 'query size') stream(f)
call charout f, 'd'
say stream(f, 'c', 'flush') stream(f, 'c', 'query size') chars(f)
call charout f, 'e'
s = .stream~new(f)
say s~chars
x = s~close
say stream(f, 'c', 'flush')
s = .stream~new(f)
say s~chars
x = s~close
call charout f
call sysfiledelete f
```

```output
READY: 3 READY
READY: 4 4
4
READY:
5
```

## Positions

r[bif.stream.seek]
`SEEK` sets a position of the stream and answers the new one. `POSITION` is
the same command. After the word there is an offset, and then options in any
order. The offset is a whole number, which may have a prefix: `=` or no prefix
for a position counted from the start of the data, 1 being its first
character; `<` for a position counted back from the end, `<0` being the one
past the last character; `+` and `-` for a position counted forward or back
from the read position with `READ`, and from the write position with `WRITE`
(see [Deviation 49](r:bif.stream.deviation.49)). A prefix is a word by itself,
also where no whitespace is around it: it may stand anywhere among the options,
after the offset too, and it ends the word before it, so that `read=3`,
`3 read =` and `= 3 read` are the same. `READ` sets the read
position, `WRITE` the write position, and when neither is given a stream open
for reading and writing has both set to the answer, and a `+` or `-` then
counts from the read position (see [Deviation 49](r:bif.stream.deviation.49)).
`CHAR` counts characters and
is the default; for `LINE` see [the next rule](r:bif.stream.seek.line). A
position past the end of the data is allowed: a read there finds nothing, and
a write there [fills the gap](r:bif.charout.start), except on a stream opened
`APPEND`, where [a write goes after the last
character](r:bif.stream.deviation.79) wherever the write position is. A
position that the system refuses for the file, such as one past the largest
file its file system can hold, moves nothing: `SEEK` answers 0, leaves the
state `ERROR` with the system's reason, and raises NOTREADY (Deviation 255).
A stream that is not open is opened by `SEEK`, for reading and writing. A `SEEK`
that opens it with neither `READ` nor `WRITE` sets the positions that the last
`OPEN` of the stream gave it, and so only one after an `OPEN` for reading only or
for writing only, and it sets both of a stream that had no `OPEN`. When the stream
cannot be opened, `SEEK` answers 0, raises
[NOTREADY](r:bif.index.stream.notready), leaves the state `ERROR`, and creates
nothing. The characters written to the stream before a `SEEK` are in
the file when it returns. When the standard output is a file, a `SEEK` of the
write position moves the place where all output of the program goes next,
through any stream on it: the program's own standard output, a stream that the
program made for it or `HANDLE:1`. So does one of the standard error. Such a
stream has a write position only, unless the program made it with the name
`STDOUT`: a command that names neither `READ` nor `WRITE` sets it, and a `+` or
`-` counts from it. An offset that is not a whole number or is too large for 63
bits, an option that is not one of these, a word given twice, `READ` with `WRITE`, `CHAR` with
`LINE`, a second offset, and a second prefix raise `SYNTAX 93.0`, and a
missing offset `SYNTAX 93.903`. A `SEEK` of a stream that is
[transient](r:bif.index.stream.transient) raises `SYNTAX 93.958`, also when
the `SEEK` itself opened it ([Deviation 80](r:bif.stream.deviation.80)).

```rexx
f = 'spec-stream-seek.tmp'
call sysfiledelete f
call charout f, '0123456789'
say stream(f, 'c', 'seek 3') stream(f, 'c', 'query position read') stream(f, 'c', 'query position write')
say stream(f, 'c', 'seek =5 read') stream(f, 'c', 'query position read') stream(f, 'c', 'query position write')
say stream(f, 'c', 'seek +2 read') charin(f, , 1)
say stream(f, 'c', 'seek -2 read') charin(f, , 1)
say stream(f, 'c', 'seek <2 read') charin(f, , 1)
say stream(f, 'c', 'seek <0 read') stream(f, 'c', 'seek <1 write') stream(f, 'c', 'position 4 read')
say stream(f, 'c', 'seek read 4') stream(f, 'c', 'seek char write 6') stream(f, 'c', 'query position write')
say stream(f, 'c', 'seek 2 write') charout(f, 'W') c2x(charin(f, 1, 10))
say stream(f, 'c', 'seek 20 read') stream(f, 'c', 'query position read') stream(f)
say '[' || charin(f, , 2) || ']'
signal on syntax name a
say stream(f, 'c', 'seek x read')
a: say condition('o')~code
signal on syntax name b
say stream(f, 'c', 'seek 2 read write')
b: say condition('o')~code
signal on syntax name c
say stream(f, 'c', 'seek')
c: say condition('o')~code
call stream f, 'c', 'close'
call sysfiledelete f
```

```output
3 3 3
5 5 3
7 6
6 5
9 8
11 10 4
4 6 6
2 0 30573233343536373839
20 20 READY
[]
93.0
93.0
93.903
```

> **Note.** The data is `0123456789`. The character written after
> `seek 2 write` is `W`, in place of the `1`, as the hex string shows. The
> position `<2` is the one two characters back from the end of the data, the
> character `8`.

```rexx
f = 'spec-stream-position.tmp'
call sysfiledelete f
call charout f, 'abcdef'
call charout f
say stream(f, 'c', 'position 3') stream(f) charin(f)
call charout f
say stream(f, 'c', 'p 5') stream(f) charin(f)
call charout f
call sysfiledelete f
```

```output
3 READY c
5 READY e
```

```rexx
f = 'spec-stream-seekmore.tmp'
none = 'spec-stream-seekmore-none.tmp'
call sysfiledelete f
call sysfiledelete none
call charout f, '0123456789'
call charout f
n = 0
call on notready name nr
say stream(none, 'c', 'seek 1') stream(none) (stream(none, 'c', 'query exists') == '')
say stream(none, 'c', 'seek 1 write') stream(none) (stream(none, 'c', 'query exists') == '')
say stream(f, 'c', 'open read') stream(f, 'c', 'seek 2 read') stream(f, 'c', 'seek 0 read') stream(f, 'c', 'seek 3 read')
say stream(f, 'c', 'close')
say stream(f, 'c', 'open both') stream(f, 'c', 'seek 0')
say stream(f, 'c', 'seek 1') stream(f, 'c', 'seek =2')
call try "stream(f, 'c', 'seek 1 2')"
call try "stream(f, 'c', 'seek = + 2')"
call try "stream(f, 'c', 'seek 2 read read')"
call try "stream(f, 'c', 'seek 2 char line')"
call try "stream(f, 'c', 'seek 2 write read')"
call try "stream(f, 'c', 'seek 1.5')"
call try "stream(f, 'c', 'seek 9223372036854775808')"
call try "stream(f, 'c', 'seek 2 bogus')"
call try "stream('/dev/null', 'c', 'open') stream('/dev/null', 'c', 'seek 1')"
call stream '/dev/null', 'c', 'close'
call stream f, 'c', 'close'
call sysfiledelete f
exit
nr: n = n + 1
return
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say left(arg(1), 48) '=> [' || r || ']'
  return
bad: say left(arg(1), 48) '=>' condition('o')~code
  return
```

```output
0 ERROR 1
0 ERROR 1
READY: 2 0 3
READY:
READY: 0
1 2
stream(f, 'c', 'seek 1 2')                       => 93.0
stream(f, 'c', 'seek = + 2')                     => 93.0
stream(f, 'c', 'seek 2 read read')               => 93.0
stream(f, 'c', 'seek 2 char line')               => 93.0
stream(f, 'c', 'seek 2 write read')              => 93.0
stream(f, 'c', 'seek 1.5')                       => 93.0
stream(f, 'c', 'seek 9223372036854775808')       => 93.0
stream(f, 'c', 'seek 2 bogus')                   => 93.0
stream('/dev/null', 'c', 'open') stream('/dev/nu => 93.958
```

```rexx
f = 'spec-stream-seekprefix.tmp'
call sysfiledelete f
call charout f, '0123456789'
say stream(f, 'c', 'seek read=3') stream(f, 'c', 'seek 3 read =') stream(f, 'c', 'seek = 3 read')
say stream(f, 'c', 'seek 2 read <') stream(f, 'c', 'seek read<2') stream(f, 'c', 'seek 1 read-')
signal on syntax name a
say stream(f, 'c', 'seek 3read')
a: say condition('o')~code
call stream f, 'c', 'close'
call sysfiledelete f
```

```output
3 3 3
9 9 8
93.0
```

```rexx
f = 'spec-stream-seekwrites.tmp'
call sysfiledelete f
s = .stream~new(f)
say s~open('write replace') s~charout('data') s~seek('1 write') .stream~new(f)~query('size')
say s~close
call sysfiledelete f
```

```output
READY: 0 1 4
READY:
```

r[bif.stream.seek.line]
With `LINE`, the offset counts [lines](r:bif.index.stream.line-end) and not
characters: `=` counts from the first line, being line 1, and `+` and `-`
from the line the position is in (see [Deviation 56](r:bif.stream.deviation.56)). The position is set to the start of the
line, and the answer is the line number. A line number past the last line
sets the position to the end of the data, and the answer is the number of
the line that position is in, which is [one more than the line ends before
it](r:bif.stream.query.position) whether or not the last line has a line
end. The prefix `<` with `LINE` is not specified.
A `SEEK` by line of a text stream that was opened for writing only answers 0
and raises NOTREADY; see [Deviation 55](r:bif.stream.deviation.55).

```rexx
f = 'spec-stream-line.tmp'
call sysfiledelete f
call lineout f, 'ab'
call lineout f, 'cd'
call lineout f, 'ef'
call lineout f
say stream(f, 'c', 'seek =2 read line') linein(f)
say stream(f, 'c', 'seek =3 read line') stream(f, 'c', 'seek -1 read line') linein(f)
say stream(f, 'c', 'seek =1 read line') stream(f, 'c', 'seek +2 read line') linein(f)
say stream(f, 'c', 'seek 9 read line') stream(f, 'c', 'query position read') chars(f)
say stream(f, 'c', 'seek 2 write line') charout(f, 'X') stream(f, 'c', 'close')
say c2x(charin(f, 1, 100))
call lineout f
call sysfiledelete f
```

```output
2 cd
3 2 cd
1 3 ef
4 10 0
2 0 READY:
61620A58640A65660A
```

r[bif.stream.query.position]
`QUERY POSITION` answers the read position of the stream, or, with the option
`WRITE`, the write position, with `READ` the read position; with no option a
stream open for reading and writing answers its read position, and one open
for one thing the position that it has. The option `CHAR` counts characters
and is the default; `LINE` counts lines, and the answer is the number of the
line that the position is in: one more than the number of line ends before the
position, for the read position and the write position alike. When counting
lines requires a read and that read fails, the query raises `NOTREADY` in
the caller and gives the stream's error description as the result. The
position after the last character of a last line that has no line end is in
that line, not in a line after it ([Deviation
167](r:bif.stream.deviation.167)). Each option may be shortened to its first
letter. The option `SYS` may be given alone, and it answers the position of the
host's own file offset in characters, counted from 0 as the host counts, where
the other positions count from 1. For a stream that has just been opened for
reading, with nothing read and nothing positioned, nothing has been consumed,
so the answer is 0 ([Deviation 171](r:bif.stream.deviation.171)); after a read or a positioning it is not specified, because
it depends on how much the stream has read ahead. A stream that is not open has no positions, and the answer is the
null string; so is the answer for a standard stream that is
[transient](r:bif.index.stream.transient) (see [Deviation
100](r:bif.stream.deviation.100)). On a stream opened `APPEND`, the write
position after a write is just after the last character, wherever the write
was asked to go (see [Deviation 79](r:bif.stream.deviation.79)). An open
stream that is transient answers 1. Two of `READ` and `WRITE`, two of `CHAR`
and `LINE`, a word given twice, `SYS` with another word, and a word that is
none of these raise `SYNTAX 93.0`.

```rexx
f = 'spec-stream-qpos.tmp'
call sysfiledelete f
call charout f, 'ab' || '0a'x || 'cd' || '0a'x || 'ef'
call charout f
say '['stream(f, 'c', 'query position')']'
say stream(f, 'c', 'open')
say stream(f, 'c', 'query position') stream(f, 'c', 'query position read') stream(f, 'c', 'query position write')
x = charin(f, , 4)
say stream(f, 'c', 'query position') stream(f, 'c', 'query position read line') stream(f, 'c', 'query pos r c')
say stream(f, 'c', 'seek 1 write') stream(f, 'c', 'q pos w')
say stream(f, 'c', 'close')
say stream(f, 'c', 'open read') stream(f, 'c', 'query position')
call stream f, 'c', 'close'
call sysfiledelete f
```

```output
[]
READY:
1 1 9
5 2 5
1 1
READY:
READY: 1
```

```rexx
f = 'spec-stream-qposopts.tmp'
call sysfiledelete f
call charout f, 'ab' || '0a'x || 'cd' || '0a'x || 'ef' || '0a'x
call charout f
say stream(f, 'c', 'open read') stream(f, 'c', 'query position write') stream(f, 'c', 'query position read line')
say stream(f, 'c', 'close')
say stream(f, 'c', 'open write') stream(f, 'c', 'query position') stream(f, 'c', 'query position write') stream(f, 'c', 'query position read')
say stream(f, 'c', 'close')
say stream(f, 'c', 'open binary reclength 3') stream(f, 'c', 'query position line') stream(f, 'c', 'query position')
say translate(linein(f), '/', '0a'x) stream(f, 'c', 'query position line') stream(f, 'c', 'query position')
say stream(f, 'c', 'seek 8 read') stream(f, 'c', 'query position line') stream(f, 'c', 'query position write line')
say stream(f, 'c', 'close')
say stream(f, 'c', 'open') stream(f, 'c', 'seek 3 read') stream(f, 'c', 'query position read line') stream(f, 'c', 'seek 4 read') stream(f, 'c', 'query position read line')
say stream('/dev/null', 'c', 'open') stream('/dev/null', 'c', 'query position') stream('/dev/null', 'c', 'query position write')
call try "stream(f, 'c', 'query position read write')"
call try "stream(f, 'c', 'query position write read')"
call try "stream(f, 'c', 'query position char line')"
call try "stream(f, 'c', 'query position line char')"
call try "stream(f, 'c', 'query position read read')"
call try "stream(f, 'c', 'query position char char')"
call try "stream(f, 'c', 'query position sys read')"
call try "stream(f, 'c', 'query position write sys')"
call try "stream(f, 'c', 'query position 1')"
call try "stream(f, 'c', 'query position bogus')"
call stream f, 'c', 'close'
call stream '/dev/null', 'c', 'close'
call sysfiledelete f
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say left(arg(1), 48) '=> [' || r || ']'
  return
bad: say left(arg(1), 48) '=>' condition('o')~code
  return
```

```output
READY: 0 1
READY:
READY: 10 10 1
READY:
READY: 1 1
ab/ 2 4
8 3 4
READY:
READY: 3 1 4 2
READY: 1 1
stream(f, 'c', 'query position read write')      => 93.0
stream(f, 'c', 'query position write read')      => 93.0
stream(f, 'c', 'query position char line')       => 93.0
stream(f, 'c', 'query position line char')       => 93.0
stream(f, 'c', 'query position read read')       => 93.0
stream(f, 'c', 'query position char char')       => 93.0
stream(f, 'c', 'query position sys read')        => 93.0
stream(f, 'c', 'query position write sys')       => 93.0
stream(f, 'c', 'query position 1')               => 93.0
stream(f, 'c', 'query position bogus')           => 93.0
```

## Asking about the file

r[bif.stream.query.exists]
`QUERY EXISTS` answers the full name of the file, as
[QUALIFY](r:bif.qualify.relative) makes it, if it exists, and the null string if not. A
directory is not a file for it, and the answer for one is the null string. It
does not create the file, and it does not depend on the stream being open. For
a standard stream the answer is its name: `STDIN`, `STDOUT` or `STDERR`.

```rexx
f = 'spec-stream-exists.tmp'
call sysfiledelete f
say '['stream(f, 'c', 'query exists')']' '['stream('.', 'c', 'query exists')']'
call charout f, 'abc'
say stream(f, 'c', 'query exists') == qualify(f)
call charout f
say stream(f, 'c', 'query exists') == qualify(f)
call sysfiledelete f
say '['stream(f, 'c', 'query exists')']'
say stream('stdin', 'c', 'query exists') stream('STDERR:', 'c', 'query exists')
```

```output
[] []
1
1
[]
STDIN STDERR
```

r[bif.stream.query.size]
`QUERY SIZE` answers the number of characters of the file, 0 for
an empty file, for a directory and for a device, and the null string for a name
that is not a file. Characters written are counted at once, whether or not the stream is
open. For a standard stream that is not closed it is the file that the standard
input, output or error is connected to, whatever other files there are of the
stream's name, and the answer is 0 when that is not a file, as for a pipe.

```rexx
f = 'spec-stream-size.tmp'
call sysfiledelete f
say '['stream(f, 'c', 'query size')']' stream('.', 'c', 'query size')
call charout f
say stream(f, 'c', 'query size')
call charout f, 'a' || '0d0a'x
say stream(f, 'c', 'query size')
call charout f, 'bc'
say stream(f, 'c', 'query size') chars(f)
call charout f
call sysfiledelete f
```

```output
[] 0
0
3
5 5
```

```rexx
p = 'spec-stream-size-standard.rex'
o = 'spec-stream-size-standard.out'
call sysfiledelete p
call sysfiledelete 'stdout'
call lineout './stdout', 'a file of that name'
call lineout './stdout'
call lineout p, "call charout 'stderr', 'abc'"
call lineout p, "say stream('stderr', 'c', 'query size') .stderr~query('size')"
call lineout p, "parse value stream('stderr', 'c', 'query timestamp') with now '-'"
call lineout p, "say (now >= 2024) (.stderr~query('datetime') \== '')"
call lineout p, "say .stdout~query('size') .stream~new('stdout')~~open~query('size')"
call lineout p, "say '['.stdout~query('datetime')']'"
call lineout p
address system 'rexx' p '2>' o
call sysfiledelete p
call sysfiledelete o
call sysfiledelete 'stdout'
```

```output
3 3
1 1
0 0
[]
```

r[bif.stream.query.type]
`QUERY STREAMTYPE` answers `PERSISTENT` for an open file, a stream that can be
positioned, `TRANSIENT` for an open stream that cannot, such as the standard
input when it is a pipe, a terminal or a socket, and `UNKNOWN` for a stream
that is not open: a file that is closed, a name that is not a file, a
directory. A transient standard input is read line by line, its `supplier`
included.

```rexx
f = 'spec-stream-type.tmp'
call sysfiledelete f
say stream(f, 'c', 'query streamtype') stream('.', 'c', 'query streamtype')
call charout f, 'a'
say stream(f, 'c', 'query streamtype') stream('stdin', 'c', 'query streamtype')
call charout f
say stream(f, 'c', 'query streamtype')
call sysfiledelete f
```

```output
UNKNOWN UNKNOWN
PERSISTENT TRANSIENT
UNKNOWN
```

r[bif.stream.query.time]
`QUERY TIMESTAMP` answers the date and time that the file was last changed
as `yyyy-mm-dd hh:mm:ss`, and `QUERY DATETIME` the same moment as
`mm-dd-yy hh:mm:ss`; the null string for a name that is not a file, as
that of a device. For a directory they answer its time. For a standard stream that is not closed they
answer for the file that `QUERY SIZE` measures, and the null string when it is
not connected to a file. Both queries use the program's time zone
from `TZ`, as [the TIME rule](r:bif.time.zone) says.

```rexx
f = 'spec-stream-time.tmp'
call sysfiledelete f
say '['stream(f, 'c', 'query timestamp')']' '['stream(f, 'c', 'query datetime')']'
call charout f, 'a'
call charout f
ts = stream(f, 'c', 'query timestamp')
dt = stream(f, 'c', 'query datetime')
say translate(ts, copies('9', 10), '0123456789') translate(dt, copies('9', 10), '0123456789')
say (substr(dt, 1, 2) == substr(ts, 6, 2)) (substr(dt, 4, 2) == substr(ts, 9, 2)),
    (substr(dt, 7, 2) == substr(ts, 3, 2)) (substr(dt, 10) == substr(ts, 12))
say length(stream('.', 'c', 'query timestamp')) length(stream('.', 'c', 'query datetime'))
say '['stream('/dev/null', 'c', 'query timestamp')']' stream('/dev/null', 'c', 'query size')
call sysfiledelete f
```

```output
[] []
9999-99-99 99:99:99 99-99-99 99:99:99
1 1 1 1
19 17
[] 0
```

```rexx
f = 'spec-stream-time-zone.tmp'
call value 'TZ', 'UTC0', 'ENVIRONMENT'
call charout f, 'a'
call charout f
say SysSetFileDateTime(f, '2020-12-31', '23:30:00')
say stream(f, 'c', 'query timestamp')
call value 'TZ', 'EET-2', 'ENVIRONMENT'
say stream(f, 'c', 'query timestamp')
say .stream~new(f)~query('datetime')
call value 'TZ', 'UTC0', 'ENVIRONMENT'
say SysSetFileDateTime(f, '1969-07-01', '04:30:00')
call value 'TZ', 'AST4', 'ENVIRONMENT'
say stream(f, 'c', 'query timestamp')
say .stream~new(f)~query('datetime')
call SysFileDelete f
```

```output
0
2020-12-31 23:30:00
2021-01-01 01:30:00
01-01-21 01:30:00
0
1969-07-01 00:30:00
07-01-69 00:30:00
```

r[bif.stream.query.handle]
`QUERY HANDLE` answers the host's handle for a stream that is open, a whole
number, and the null string for one that is not.

```rexx
f = 'spec-stream-handle.tmp'
call sysfiledelete f
say '['stream(f, 'c', 'query handle')']'
call charout f, 'a'
say datatype(stream(f, 'c', 'query handle'), 'W')
call charout f
say '['stream(f, 'c', 'query handle')']'
call sysfiledelete f
```

```output
[]
1
[]
```

r[bif.stream.query.words]
The word after `QUERY` is `EXISTS`, `SIZE`, `STREAMTYPE`, `TIMESTAMP`,
`DATETIME`, `HANDLE`, `POSITION` or `SEEK`, in either case. It may be shortened to any
of its leading letters, as far as to its first letter for `EXISTS`, `HANDLE`,
`TIMESTAMP` and `DATETIME`, to `SI` for `SIZE`, to `ST` for `STREAMTYPE` and
to `P` for `POSITION`; what a shorter word answers is not specified. `SEEK` is a second name for
`POSITION`, with its options and its answers; what a shortening of it answers
is not specified. A `QUERY` with no word, or with only whitespace, answers as
`DATETIME` does. A word that is none of them, and words after it
that the query does not take, raise `SYNTAX 93.0`.

```rexx
f = 'spec-stream-words.tmp'
call sysfiledelete f
call charout f, 'abc'
say stream(f, 'c', 'query size') stream(f, 'c', 'q si') stream(f, 'c', 'QUERY ST') stream(f, 'c', 'query streamtype')
say (stream(f, 'c', 'query e') == qualify(f)) length(stream(f, 'c', 'query t')) length(stream(f, 'c', 'query d'))
signal on syntax name a
say stream(f, 'c', 'query streamtypes')
a: say condition('o')~code
signal on syntax name b
say stream(f, 'c', 'query size 1')
b: say condition('o')~code
call charout f
call sysfiledelete f
```

```output
3 3 PERSISTENT PERSISTENT
1 19 17
93.0
93.0
```

```rexx
f = 'spec-stream-qseek.tmp'
call sysfiledelete f
call charout f, 'ab' || '0a'x || 'cd' || '0a'x || 'ef'
call charout f
say '['stream(f, 'c', 'query seek')']' '['stream(f, 'c', 'QUERY SEEK read line')']'
say stream(f, 'c', 'open read') stream(f, 'c', 'query seek') stream(f, 'c', 'query seek write')
x = charin(f, , 4)
say stream(f, 'c', 'query seek') stream(f, 'c', 'query seek read line') (stream(f, 'c', 'query seek') == stream(f, 'c', 'query position'))
signal on syntax name a
say stream(f, 'c', 'query seek read write')
a: say condition('o')~code
signal on syntax name b
say stream(f, 'c', 'query seeker')
b: say condition('o')~code
call stream f, 'c', 'close'
call sysfiledelete f
```

```output
[] []
READY: 1 0
5 2 1
93.0
93.0
```

```rexx
f = 'spec-stream-qempty.tmp'
call sysfiledelete f
call charout f, 'abc'
call charout f
say (stream(f, 'c', 'query') == stream(f, 'c', 'query datetime')) (stream(f, 'c', 'query   ') == stream(f, 'c', 'query datetime'))
say length(stream(f, 'c', 'query')) (stream(f, 'c', 'query') == stream(f, 'c', 'query timestamp'))
say stream(f, 'c', 'open') (stream(f, 'c', 'query ') == stream(f, 'c', 'query d'))
say '['stream('spec-stream-qempty-none.tmp', 'c', 'query')']' '['stream('spec-stream-qempty-none.tmp', 'c', 'query datetime')']'
call stream f, 'c', 'close'
call sysfiledelete f
```

```output
1 1
17 0
READY: 1
[] []
```

## The standard streams

r[bif.stream.std]
The standard input, output and error streams are open from the start of the
program, and their state is `READY`. Their names are those of
[the standard names](r:bif.index.stream.std). The standard input is
transient when it is a pipe, and the commands that need positions are not for
a transient stream: a `SEEK` or `POSITION` of it raises `SYNTAX 93.958`.
`OPEN` of a standard stream answers `READY:` whatever its options are, and the
stream reads or writes the same input or output as before ([its
rule](r:bif.stream.std.open)).

```rexx
say stream('stdin') stream('STDOUT:') stream('stderr') stream('stdin', 'd')
signal on syntax name a
say stream('stdin', 'c', 'seek 1')
a: say condition('o')~code
```

```output
READY READY READY READY:
93.958
```

```rexx
say stream('stdin', 'c', 'open') stream('stdin', 'c', 'open read write nosuch') stream('stdin')
```

```output
READY: READY: READY
```

r[bif.stream.std.open]
What a program writes to its standard output or error stream after an `OPEN` of
it stays, whatever the options are, also where the program ends without a
`FLUSH` or `CLOSE` of the stream.

```rexx
say 'before'
say stream('stdout', 'c', 'open write')
say 'after'
```

```output
before
READY:
after
```

r[bif.stream.handle]
A stream named `HANDLE:n`, in any case, reads and writes the open descriptor
`n` of the process: `HANDLE:0`, `HANDLE:1` and `HANDLE:2` the standard input,
output and error streams, and any other number a descriptor that some other
stream or other code holds, such as the one `QUERY HANDLE` answers for a file.
Closing the stream leaves descriptor `n` open. An open with `APPEND`,
`REPLACE` or a `SHARE` option raises `SYNTAX 93.0`: the descriptor is already
open as it is. An explicit open takes the mode its options name, whatever the
descriptor was opened with, so `open('read')` on a descriptor open only for
writing answers `READY:` and its reads then fail; an implicit open takes the
descriptor's own mode. What opens a file implicitly opens such a stream too,
`CHARS`, `LINES` and a read of nothing included, and leaves it `READY:`.
Nothing exists by such a name: `QUERY EXISTS` answers
the null string, open or not. Once the stream is open, `qualify` answers the
name as written; before, it answers the name resolved as a file's, and `QUERY
SIZE` and `QUERY DATETIME` answer for a file of that name, as for any other
stream. Once opened, `QUERY SIZE` answers the byte count of the descriptor's
regular file, or 0 when the descriptor does not refer to a regular file.
Where reads and writes through a `HANDLE:` stream land relative to those
through another stream on the same descriptor ([Deviation
272](r:bif.stream.deviation.272)), what a `HANDLE:` stream does with a number that names no open descriptor, and which of the descriptors the
interpreter holds for itself it reaches, are not specified.

```rexx
f = 'spec-stream-handle.tmp'
call sysfiledelete f
file = .stream~new(f)
file~open('write replace')
h = file~query('handle')
hs = .stream~new('HANDLE:' || h)
signal on syntax name refused
x = .stream~new('HANDLE:' || h)~open('write append')
refused: say 'append' condition('o')~code
say hs~lineout('first') '[' || hs~query('exists') || ']' hs~close -
  hs~qualify~changestr(h, 'H')
say file~close
say .stream~new(f)~arrayIn~toString(, ' ')
call sysfiledelete f
```

```output
append 93.0
0 [] READY: HANDLE:H
READY:
first
```

```rexx
say stream('HANDLE:2', 'd')
say chars('HANDLE:2') stream('HANDLE:2', 'd')
say stream('HANDLE:2', 'c', 'close') stream('HANDLE:2', 'd')
say charin('HANDLE:2', , 0)'|' stream('HANDLE:2', 'd')
```

```output
UNKNOWN:
0 READY:
READY: UNKNOWN:
| READY:
```

r[bif.stream.close.standard]
`CLOSE` of the standard output or error closes it as it
[closes any stream](r:bif.stream.close), and the output written after it
appears at once. For the standard input see
[Deviation 98](r:bif.index.stream.lifetime.deviation.98).

```rexx
say 'one'
r = stream('stdout', 'c', 'close')
s = stream('stdout')
call lineout 'stdout', r s
say 'two' stream('stdout')
```

```output
one
READY: UNKNOWN
two READY
```

## Deviations

r[bif.stream.deviation.49]
On a stream open for reading and writing, a relative `SEEK` with `READ` moves
from the read position, and one with `WRITE` from the write position, whatever
operation came before. One with neither option moves from the read position.
ooRexx counts from a position that it tracks, which can be the other one: with
neither option, the position that the last read, write or `SEEK` used, and the
write position when there has been none since the stream was opened. The read
position of a stream that is closed and opened again is 1, and a relative `SEEK`
that moves from the read position counts from there; ooRexx counts on from where
the buffer of its earlier reads ended. One with `WRITE` counts from the write
position that [OPEN](r:bif.stream.open.mode) sets.

```rexx
f = 'spec-stream-dev49.tmp'
call sysfiledelete f
call lineout f, 'ab'
call lineout f, 'cd'
call lineout f, 'ef'
call lineout f
say stream(f, 'c', 'open')
say stream(f, 'c', 'seek +1 read') stream(f, 'c', 'query position read')
say stream(f, 'c', 'open')
x = charin(f, , 3)
say stream(f, 'c', 'seek +1 write') stream(f, 'c', 'query position read')
say stream(f, 'c', 'open')
say stream(f, 'c', 'seek +2') stream(f, 'c', 'query position write')
x = charin(f, , 2)
call charout f, 'X'
say stream(f, 'c', 'seek -1') stream(f, 'c', 'query position write')
call stream f, 'c', 'close'
call sysfiledelete f
```

```output
READY:
2 2
READY:
11 4
READY:
3 3
4 4
```

```rexx
f = 'spec-stream-dev49-reopened.tmp'
call sysfiledelete f
call charout f, 'abcdefghij'
call charout f
s = .stream~new(f)
say s~open('read') s~charin(, 3) s~close
say s~open('read') s~query('position read') s~seek('+1') s~charin
s~close
call sysfiledelete f
```

```output
READY: abc READY:
READY: 1 2 b
```

r[bif.stream.deviation.55]
A stream opened `WRITE` reads nothing: a read fails and the state is `ERROR`,
`CHARS` and `LINES` answer 0, and positioning by line is `NOTREADY`: a `SEEK`
by line answers 0 and a LINEOUT that gives a line answers 1. ooRexx opens it
for reading and writing.

```rexx
f = 'spec-stream-dev55.tmp'
call sysfiledelete f
call charout f, 'ab' || '0a'x || 'cd'
call charout f
say stream(f, 'c', 'open write')
x = charin(f, 1, 1)
say '[' || x || ']' stream(f) chars(f) lines(f) lines(f, 'C')
n = 0
call on notready name nr
say stream(f, 'c', 'seek 1 write line')
say n
say lineout(f, 'M', 1)
say n
call stream f, 'c', 'close'
call sysfiledelete f
exit
nr: n = n + 1
return
```

```output
READY:
[] ERROR 0 0 0
0
1
1
2
```

r[bif.stream.deviation.56]
A `SEEK` by line with `+` or `-` counts from the line the position is in, and
LINEIN with a `line` reads from the start of that line, whatever character
operation came before. In ooRexx, after a character operation a relative
`SEEK` by line counts from the start of the data, and a LINEIN of the line
that `QUERY POSITION READ LINE` has just answered reads from the read position
and not from the start of that line. LINEOUT with a `line` writes at the start of
that line in the same way, also on a standard output that is a file opened for
reading and writing. In ooRexx, after a CHAROUT over the end of a line that the
program wrote, it can write on another line.

```rexx
f = 'spec-stream-dev56.tmp'
call sysfiledelete f
call lineout f, 'line1'
call lineout f, 'line2'
call lineout f, 'line3'
call lineout f
x = charin(f, 8, 1)
say stream(f, 'c', 'seek +1 read line') linein(f)
call stream f, 'c', 'close'
x = charin(f, 8, 1)
say stream(f, 'c', 'query position read line') linein(f, 2)
call stream f, 'c', 'close'
call sysfiledelete f
```

```output
3 line3
2 line2
```

```rexx
p = 'spec-stream-dev56.rex'
o = 'spec-stream-dev56.out'
call sysfiledelete p
call sysfiledelete o
call lineout o, 'one'
call lineout o, 'two'
call lineout o, 'three'
call lineout o, 'last'
call lineout o
call lineout p, "say 'one'"
call lineout p, "call charout , '-+', 4"
call lineout p, "call lineout , 'LAST', 3"
call lineout p
address system 'rexx' p '1<>' o
do while lines(o) > 0
  say linein(o)
end
call lineout o
call sysfiledelete p
call sysfiledelete o
```

```output
one-+wo
three
LAST
```

r[bif.stream.deviation.57]
`QUERY POSITION ... LINE` answers the line that the position is in, and 0 for
the write position of a stream open for reading only. ooRexx answers a line
number it tracks. It counts the part line at the end of a stream's first `charOut`
as a whole line, for all later answers too, and leaves out the line ends that
later `charOut` calls write. The lines that a file had before count on a standard
output or error that is appended to it too, as on a stream that the program opens,
where ooRexx counts them for the latter only.

```rexx
f = 'spec-stream-dev57.tmp'
call sysfiledelete f
call charout f, 'ab' || '0a'x || 'cd' || '0a'x || 'ef'
call charout f
say stream(f, 'c', 'open')
say stream(f, 'c', 'query position write line') stream(f, 'c', 'query position write')
say stream(f, 'c', 'close')
say stream(f, 'c', 'open read')
say stream(f, 'c', 'query position write line') stream(f, 'c', 'query position read line')
call stream f, 'c', 'close'
call sysfiledelete f
call charout f, 'ab'
say stream(f, 'c', 'query position write line')
call lineout f, 'cd'
say stream(f, 'c', 'query position write line')
call charout f, 'ef' || '0a'x || 'gh' || '0a'x
say stream(f, 'c', 'query position write line')
call stream f, 'c', 'close'
call sysfiledelete f
```

```output
READY:
3 9
READY:
READY:
0 1
1
2
4
```

```rexx
p = 'spec-stream-dev57.rex'
o = 'spec-stream-dev57.out'
call sysfiledelete p
call sysfiledelete o
call lineout o, 'one'
call lineout o, 'two'
call lineout o
call lineout p, "say 'three'"
call lineout p, "say .stdout~query('position write line')"
call lineout p
address system 'rexx' p '>>' o
say linein(o, 4)
call lineout o
s = .stream~new(o)
say s~open('write append') s~query('position write line') s~close
call sysfiledelete p
call sysfiledelete o
```

```output
4
READY: 5 READY:
```

r[bif.stream.deviation.59]
A `SEEK` or `POSITION` to a position below 1 answers 0, raises NOTREADY and
moves nothing; so does one of the write position of a stream open for reading
only. ooRexx answers a position it has not checked.

```rexx
f = 'spec-stream-dev59.tmp'
call sysfiledelete f
call charout f, 'abc'
call charout f
say stream(f, 'c', 'open read')
n = 0
call on notready name nr
say stream(f, 'c', 'seek 0 read') stream(f, 'c', 'query position read') n
say stream(f, 'c', 'seek -9 read') stream(f, 'c', 'query position read') n
say stream(f, 'c', 'seek 2 write') n
call stream f, 'c', 'close'
call sysfiledelete f
exit
nr: n = n + 1
return
```

```output
READY:
0 1 0
0 1 1
0 2
```

r[bif.stream.deviation.79]
On a stream opened `APPEND`, every write goes after the last character,
wherever the write position has been set: a position past the end leaves no
gap, and a position in data written since the stream was opened does not
overwrite it. The write position cannot be moved into the data that the file
held when it was opened: a `SEEK` of it there answers 0, and a CHAROUT or
LINEOUT that names a position there writes nothing, all of them `NOTREADY`.
After a write, the write position is just after the last character, wherever
the write was asked to go. ooRexx differs there: it moves the position, and
the write goes after the last character as any other does; the write position
it reports afterwards is the one that a CHAROUT start named, or that a `SEEK`
set, moved past the characters written. The empty-output form of `LINEOUT`
also requests a position. The second example attempts to move the write
position back into the original file without passing a line. The request
raises NOTREADY and leaves the write position unchanged. ooRexx moves the
position to 1 and answers 0. The next write appends to the same place on both
interpreters.

```rexx
f = 'spec-stream-dev79.tmp'
call sysfiledelete f
call charout f, 'abcdefgh'
call charout f
n = 0
call on notready name nr
say stream(f, 'c', 'open append')
say stream(f, 'c', 'seek 2 write')
say n stream(f, 'c', 'query position write')
say charout(f, 'Y', 1)
say n
say stream(f, 'c', 'seek 9 write') charout(f, 'Z', 9)
say stream(f, 'c', 'seek 20 write') charout(f, 'W') charout(f, 'V', 10) n
say stream(f, 'c', 'query position write') charout(f, 'U', 100),
    stream(f, 'c', 'query position write')
call stream f, 'c', 'close'
say charin(f, 1, 100)
call sysfiledelete f
exit
nr: n = n + 1
return
```

```output
READY:
0
1 9
1
2
9 0
20 0 0 2
12 0 13
abcdefghZWVU
```

```rexx
f = 'spec-stream-append-position.tmp'
call charout f, 'abcdefghijklm'
call charout f
say stream(f, 'c', 'open both binary reclength 4 append')
say charout(f, 'x')
say lineout(f, , 1) stream(f, 'c', 'query position write')
say charout(f, 'abc')
call stream f, 'c', 'close'
say '['charin(f, 1, 100)']'
call sysfiledelete f
```

```output
READY:
0
1 17
0
[abcdefghijklmx  abc]
```

r[bif.stream.deviation.80]
A `SEEK` or `POSITION` of a [transient](r:bif.index.stream.transient) stream
that nothing has opened opens the stream and then raises `SYNTAX 93.958`, as
any positioning of a transient stream does. The stream stays open. ooRexx
answers 1 to that first `SEEK`, and raises `SYNTAX 93.958` only from the
second.

```rexx
signal on syntax
say stream('/dev/null', 'c', 'seek 1')
exit
syntax: say condition('o')~code
say stream('/dev/null')
```

```output
93.958
READY
```

r[bif.stream.deviation.100]
`QUERY POSITION` of a standard stream that is
[transient](r:bif.index.stream.transient) answers the null string, with any
option, because a transient stream has no position. ooRexx answers 1.

```rexx
say '[' || stream('stdin', 'c', 'query position') || ']',
    '[' || stream('stdout', 'c', 'query position write') || ']',
    '[' || stream('stderr', 'c', 'query position read line') || ']'
```

```output
[] [] []
```

r[bif.stream.deviation.167]
The line that a position is in is one more than the number of line ends
before it, for the write position as for the read position, and so it is for a
position just after the last character of a last line that has no line end: it
is in that line. `QUERY POSITION WRITE LINE` answers 3 there for data `ab`, `cd`
and `ef` with no line end after `ef`, and so does a `SEEK` by `LINE` past the
last line, with `READ` or `WRITE`. A `LINEOUT` at that write position continues
the line. ooRexx answers 4 for the write position, and 3 for the read position
at the same character.

```rexx
f = 'spec-stream-lastline.tmp'
call sysfiledelete f
call charout f, 'ab' || '0a'x || 'cd' || '0a'x || 'ef'
call charout f
say stream(f, 'c', 'open')
say stream(f, 'c', 'query position write') stream(f, 'c', 'query position write line') stream(f, 'c', 'query position read line')
say stream(f, 'c', 'seek =20 write line') stream(f, 'c', 'query position write') stream(f, 'c', 'seek =20 read line')
say stream(f, 'c', 'seek 9 read') stream(f, 'c', 'query position read line') stream(f, 'c', 'query position write line')
say lineout(f, 'X') stream(f, 'c', 'query position write line')
say stream(f, 'c', 'close')
say translate(charin(f, 1, 100), '/', '0a'x)
call stream f, 'c', 'close'
call sysfiledelete f
call charout f, 'ab' || '0a'x || 'cd' || '0a'x || 'ef'
call charout f
s = .stream~new(f)
say s~open('both') s~position('9 write') s~query('position write line') s~position('=20 write line') s~query('position write line')
say s~close
call sysfiledelete f
```

```output
READY:
9 3 1
3 9 3
9 3 3
0 4
READY:
ab/cd/efX/
READY: 9 3 3 3
READY:
```

r[bif.stream.deviation.168]
A tab is whitespace in every part of a command, as a blank is
([the rule](r:conv.string.whitespace)): the words of a command of `STREAM`,
and the words of the options that `open`, `position`, `seek` and `query` of a
`Stream` take, may be separated by blanks, by tabs, or by both, and a command
may begin and end with a tab. ooRexx accepts a tab after the word that names a
command, and raises `SYNTAX 93.0` for a tab anywhere in the options that follow
it, between them or around them, whether the command is that of `STREAM` or of
`command`, or the option string is the argument of `open`, `position`, `seek`
or `query`.

```rexx
f = 'spec-stream-tab.tmp'
call sysfiledelete f
call charout f, 'abcdef'
call charout f
t = '09'x
say stream(f, 'c', 'open' || t || 'read' || t || 'shared')
say stream(f, 'c', 'query' || t || 'position' || t || 'read' || t || 'line')
say stream(f, 'c', 'seek' || t || '=' || t || '3' || t || 'read')
say stream(f, 'c', t || 'q' || t || 'size' || t)
say stream(f, 'c', 'close')
s = .stream~new(f)
say s~command('open' || t || 'read')
say s~command('seek' || t || '2' || t || 'read') s~query('position' || t || 'read' || t || 'char')
say s~position('4' || t || 'read') s~seek(t || '5' || t)
say s~open('read' || t || 'shared')
say s~close s~command('open' || t || 'write' || t || 'append') s~close
say '['s~query(t)~length']' '['s~command(t || t)']'
signal on syntax name a
say s~command('close' || t || 'now')
a: say condition('o')~code
signal on syntax name b
say s~command('frob' || t || 'x')
b: say condition('o')~code
call sysfiledelete f
```

```output
READY:
1
3
6
READY:
READY:
2 2
4 5
READY:
READY: READY: READY:
[17] []
93.0
93.914
```

r[bif.stream.deviation.171]
`QUERY POSITION SYS` of a stream that has just been opened for reading, with
nothing read and nothing positioned, answers 0: the host has consumed nothing
from the file yet ([the rule](r:bif.stream.query.position)). ooRexx answers the
size of the file there, the offset at which it leaves the file after opening
it.

```rexx
f = 'spec-stream-qpossys.tmp'
call sysfiledelete f
call charout f, 'abcdefghij'
call charout f
say stream(f, 'c', 'open read') stream(f, 'c', 'query position sys') stream(f, 'c', 'query position')
say stream(f, 'c', 'close')
call sysfiledelete f
```

```output
READY: 0 1
READY:
```

r[bif.stream.deviation.255]
A `SEEK` by character to a position that the system refuses for the file, such
as one past the largest file its file system can hold, answers 0, moves
neither position, leaves the state `ERROR` with the system's reason and raises
NOTREADY. A `CHAROUT` whose `start` the system refuses writes nothing: it
answers the count of characters it did not write, leaves the state `ERROR`
with the system's reason and raises NOTREADY, as a write that fails does.
ooRexx answers and raises the same, but after such a `SEEK` it answers -1 for
the position, and the next `CHAROUT` lands where the stream's earlier
operations leave it, not at a position the program set: at the end of the file
after an open or a read, and one character past the position that an earlier
`SEEK` set. After either refusal it can also leave the state `NOTREADY:EOF`,
depending on what the stream did before. A LINEOUT and a `SEEK` by line are
refused in the same way for a record that would start at such a position; there
ooRexx's `SEEK` answers the line and leaves the state `READY`.

r[bif.stream.deviation.265]
An instance of `Stream` that [a redirection](r:instr.address.with.using) writes
and that cannot take a line raises [NOTREADY](r:bif.index.stream.notready) in the
code that sent the command, once for the command, as [a stream that the
instruction names](r:instr.address.with.stream.refused) does. Lines that the
instance still holds when the command is over fail later, at [the operation that
writes them](r:bif.stream.write.failed). ooRexx never raises it for an instance,
which it leaves in the state `ERROR`. A stream that the instruction names, for the
error as for the output, has the state `ERROR` in a `CALL ON NOTREADY` handler
too. ooRexx answers `UNKNOWN` there when both go to one stream, and `ERROR` when
only one does or a SIGNAL ON trap takes the condition.

```rexx
call on notready name full
told = 0
s = .stream~new('/dev/full')
s~open('write')
address system 'i=0; while [ $i -lt 3000 ]; do echo $i; i=$((i+1)); done; exit 3',
  with output using (s)
say rc told s~state
exit
full: told = told + 1
  say condition('i') condition('d') rc
  return
```

```output
CALL /dev/full 3
3 1 ERROR
```

```rexx
call on notready name full
address system 'echo a; echo b >&2' with output stream '/dev/full' error stream '/dev/full'
exit
full: say condition('d') condition('o')~additional~state
  return
```

```output
/dev/full ERROR
```

r[bif.stream.deviation.272]
Where two streams write to one open file, one of them a `HANDLE:n` stream, each
counts only what was written through itself. A LINEOUT or CHAROUT that names a
position goes by that count, so it can write over what the other stream has
written. Which output stays is not specified. ooRexx loses output in this way
too, but in some programs another part of it.

```rexx
f = 'spec-stream-dev272.tmp'
call sysfiledelete f
file = .stream~new(f)
file~open('write replace')
h = file~query('handle')
s = .stream~new('HANDLE:'h)
t = .stream~new('HANDLE:'h)
s~lineOut('one')
t~lineOut('two')
s~lineOut('three')
s~lineOut('four', 1)
s~close
t~close
file~close
text = .stream~new(f)
kept = text~charIn(1, text~chars)
text~close
call sysfiledelete f
do line over 'one', 'two', 'three', 'four'
  say line kept~contains(line)
end
```

```output
one 0
two 1
three 0
four 0
```

r[bif.stream.deviation.275]
The first character of a record has a position that 63 bits hold. A LINEOUT or
LINEIN of a line of records that would start beyond it, and a `SEEK` to such a
line, read and write nothing, move nothing and raise
[NOTREADY](r:bif.index.stream.notready). LINEOUT answers 1, LINEIN the null
string and `SEEK` 0. A LINEOUT with no string [completes the
record](r:bif.lineout.record) that the write position is inside of all the same.
ooRexx goes to another place in the file instead. There it can read or write
another record, and it reports nothing.

```rexx
f = 'spec-stream-dev275.tmp'
call sysfiledelete f
call charout f, 'abcdef'
call stream f, 'c', 'close'
s = .stream~new(f)
x = s~open('both binary reclength 3')
say s~lineout('XYZ', 6148914691236517206) s~state
say '['s~linein(6148914691236517206)']' s~state s~query('position')
say s~seek('6148914691236517206 line') s~state
x = s~close
say charin(f, 1, 9)
call stream f, 'c', 'close'
call sysfiledelete f
```

```output
1 NOTREADY
[] NOTREADY 1
0 NOTREADY
abcdef
```

r[bif.stream.deviation.280]
A halt of an activity that waits in an `OPEN` for reading of a FIFO ends the
wait: the `OPEN` answers `ERROR:4`, the number of `EINTR`, the stream is not
opened and its state is `ERROR`, and the halt is raised. Another activity that
waits to open the same FIFO goes on waiting. ooRexx goes on waiting until a
writer opens the FIFO, and raises the halt only then; where no writer comes, it
waits for good. A halt by a signal while one activity runs ends the wait with
`ERROR:4` on both. Where the process ignores or blocks the signal that correxxt
breaks the system's open off with, or a program that embeds correxxt has the
open restarted after that signal, the `OPEN` waits for a writer as ooRexx's
does, and the halt is raised once it has answered.

```rexx
f = 'spec-stream-dev280.tmp'
call sysfiledelete f
address system 'mkfifo' f
.environment~spec_fifo = f
first = .fifowaiter~new~start('read')
second = .fifowaiter~new~start('read')
call syssleep 0.2
first~halt
call syssleep 0.2
say first~result
say 'the second still waits:' (\second~completed)
call lineout f, 'a line'
call lineout f
say second~result
call sysfiledelete f
::class fifowaiter
::method read
  call on halt
  s = .stream~new(.spec_fifo)
  answer = s~open('read')
  if answer == 'READY:' then return answer s~linein
  return answer s~state
halt: return
```

```output no-oracle
ERROR:4 ERROR
the second still waits: 1
READY: a line
```

r[bif.stream.deviation.287]
A 0 byte in the options of OPEN, for the command and for the method `open`, is
a character that no option has, so the word that holds it is not allowed and
raises `SYNTAX 93.0`, as `write foo` does. ooRexx ignores the 0 byte and all
that follows it (Deviation 287).

```rexx
f = 'spec-stream-dev287.tmp'
s = .stream~new(f)
call try "s~open('write foo')"
call try "s~open('write' || '00'x || 'foo')"
call try "s~open('write' || '00'x)"
call try "stream(f, 'c', 'open write' || '00'x || 'foo')"
s~close
call sysfiledelete f
exit
try:
  signal on syntax
  interpret 'say' arg(1)
  return
syntax: say condition('o')~code
  return
```

```output
93.0
93.0
93.0
93.0
```

r[bif.stream.deviation.302]
On Windows as on every other system, a file that one stream has open can be
opened, read and written by another stream, and moved and deleted, whatever
options the two streams are opened with (Deviation 302). ooRexx on Windows
shares a file as the two opens allow: an OPEN without `SHARED`, `SHAREREAD` or
`SHAREWRITE` shares nothing, and a stream that a read or a write opens by
itself shares reading only. An OPEN that the other stream doesn't allow answers
`ERROR:13`, a LINEIN the null string, and SysFileMove and SysFileDelete of an
open file answer `32`.

---
element: CHAROUT
kind: builtin
syntax: "CHAROUT([name] [, [string] [, start]])"
ansi: "9.7.2"
rexxref: "Functions > Built-in Functions > CHAROUT (Character Output)"
deviations: [40, 60]
---

# CHAROUT

CHAROUT writes the characters of a string to a [stream](r:bif.index.stream.name)
and answers how many of them it could not write, which is 0 when the write
succeeded. Given a start it writes there; given no string it only sets the
write position or, with a name alone, closes the stream.

## Arguments

r[bif.charout.args]
`name` is a [string](r:conv.string.null) that names the stream; when it is
omitted or null, the [standard output](r:bif.index.stream.std) is written.
`string` is a string too. `start` is a [whole-number
argument](r:bif.index.stream.args) whose [value](r:bif.index.stream.value) the
stream rules give, and a [valid start](r:bif.index.stream.start). CHAROUT is
not a [String method](r:class.string.builtins). It takes three arguments at
the most, by the [call rules](r:bif.index.call.too-many), and none is
required.

```rexx
f = 'spec-charout-args.tmp'
call sysfiledelete f
signal on syntax name a
say charout(f, 'abc', 1, 1)
a: say condition('o')~code
signal on syntax name b
say charout(f, 'abc', 'two')
b: say condition('o')~code
signal on syntax name c
say charout(f, 'abc', 0)
c: say condition('o')~code
say charout(f, 12, ) charout(f, 'x', 1.0)
call charout f
say charin(f, 1, 9)
call sysfiledelete f
```

```output
40.4
40.12
40.14
0 0
x2
```

## The result

r[bif.charout.result]
CHAROUT writes the characters of `string`, in order, from the write position,
and moves the write position past them. A character written at a position
inside the data replaces the one there; written after the last character it
extends the data. The answer is
the number of characters of `string` not written, 0 when all were: it is
[written as a count](r:bif.index.count.answer), and whether it is a new
object is [not specified](r:bif.index.count.answer.deviation.4).

```rexx
f = 'spec-charout-result.tmp'
call sysfiledelete f
say charout(f, 'Jelly') charout(f, ' world') charout(f, 7 * 6)
call charout f, 'B', 1
say charin(f, 1, 20)
call sysfiledelete f
```

```output
0 0 0
Belly world42
```

r[bif.charout.start]
When `start` is given, it is the write position for this call: the first
character of the stream is at 1. If it is more than one past the last
character, the characters between the end of the data and `start` are
`'00'x`. A `start` that the system refuses for the file, such as one past the
largest file its file system can hold, writes nothing (Deviation 255).

```rexx
f = 'spec-charout-start.tmp'
call sysfiledelete f
call charout f, 'ab'
call charout f, 'Q', 5
call charout f, 'R', 3
say c2x(charin(f, 1, 20))
call sysfiledelete f
```

```output
6162520051
```

r[bif.charout.position-only]
When `string` is omitted or null and `start` is given, CHAROUT writes
nothing, sets the write position to `start` and answers 0; the next write
that gives no start begins there. If both are omitted, the call is a
[close](r:bif.charout.close). A null `string` with no `start` writes nothing
and leaves the write position alone.

```rexx
f = 'spec-charout-pos.tmp'
call sysfiledelete f
call charout f, 'abcdef'
say charout(f, , 2) charout(f, '', 4)
call charout f, 'XY'
call charout f, ''
call charout f, 'Z'
say charin(f, 1, 20)
call sysfiledelete f
```

```output
0 0
abcXYZ
```

r[bif.charout.close]
When both `string` and `start` are omitted, CHAROUT closes the stream and
answers 0. The characters written are in the stream afterwards, or
[NOTREADY is raised](r:bif.stream.write.failed.close), and its
[next use](r:bif.index.stream.lifetime) opens it afresh. CHAROUT opens a stream
that is not open in order to close it, so on a file that does not exist
this creates it; the same is true of every call of CHAROUT, even one that
writes nothing.
A standard stream is closed in the same way, and its next use opens it again,
as [the lifetime rule](r:bif.index.stream.lifetime) says; on the standard
input ooRexx differs (see [Deviation
98](r:bif.index.stream.lifetime.deviation.98)).

```rexx
f = 'spec-charout-close.tmp'
call sysfiledelete f
say stream(f, 'c', 'query exists') == ''
say charout(f)
say (stream(f, 'c', 'query exists') \== '') chars(f)
call charout f, 'abc'
say charout(f) charin(f, , 1)
call sysfiledelete f
```

```output
1
0
1 0
0 a
```

## When the write fails

r[bif.charout.fail]
When the stream cannot be written, CHAROUT writes nothing, answers the number
of characters of `string`, and raises [NOTREADY](r:bif.index.stream.notready).
That is the case when the name cannot be opened for writing, as a name in a
directory that does not exist, or a directory, and when the name is `STDIN`. A
write that fails partway, as on a full disk, at a file size limit or to a
reader that closes, answers the count of all its characters as in ooRexx, and
so does one that a halt breaks off.
A `start` below 1 raises `SYNTAX 40.14` all the same, as [the start
rule](r:bif.index.stream.start) says. A valid `start` given with the name
`STDIN` is not checked further (see [the transient
rule](r:bif.index.stream.transient)): the call fails in the same way, and
without a `string` it answers 0.

```rexx
n = 0
call on notready name nr
x = charout('spec-charout-nodir/x.tmp', 'abc')
say x n
x = charout('.', 'hello', 1)
say x n
x = charout('stdin', 'q')
say x n
exit
nr: n = n + 1
return
```

```output
3 1
5 2
1 3
```

```rexx
n = 0
call on notready name nr
say charout('stdin', 'a', 1) n
say charout('STDIN:', 'abc', 2) n
say charout('stdin', , 1) n
say n
exit
nr: n = n + 1
return
```

```output
1 0
3 1
0 2
3
```

## A long write

r[bif.charout.apart]
A write of a megabyte or more to a stream that is not a standard stream, and a
write to a pipe or FIFO that has no room for it, lets the other activities run
until it has ended, as LINEOUT's does. The characters of one write stay
together: another activity's write, read or close of the same stream object
waits for it, and the write is made as one call of the system, so that what the
system writes in one piece, such as an append or a short write to a pipe, stays
in one piece. A halt that comes during a write to a file is raised once the
write has ended. A halt ends a write to a pipe or FIFO that waits for room, a
halt that a signal asks for as well as a `halt` of the activity's message or one
that native code asks for, as a write that fails: CHAROUT answers the count of
all its characters and LINEOUT 1, the state is `ERROR` with the system's reason
for the interrupted write, NOTREADY is raised, and the clause that waited takes
the HALT ahead of its NOTREADY, as for [the standard
output](r:bif.charout.std.halt) (Deviation 10). Once the halt has come, the write
goes on as long as the pipe has room again within half a second of the last time
it had room. A pipe reports room only for `PIPE_BUF` bytes, on Linux once a
whole page of it is free, so a reader that takes 1 KiB every 50 ms makes room
every 200 ms and its write is written whole, and the HALT is taken once it has
ended. How many of the characters reached a pipe whose reader reads nothing is
not specified, and those that did stay there for its reader. ooRexx goes on
waiting. A test shows this, since the wait needs a reader outside the
program.

## The standard streams

r[bif.charout.std]
Without a `name`, CHAROUT writes to the standard output, and with the name
`STDERR` to the standard error. A `start` for the standard output or the
standard error, when it is [transient](r:bif.index.stream.transient), raises
`SYNTAX 93.958`.

```rexx
call charout , 'a'
call charout 'STDOUT:', 'b'
say charout(, 'c')
signal on syntax name a
call charout , 'd', 5
a: say condition('o')~code
signal on syntax name b
call charout 'STDERR', , 3
b: say condition('o')~code
signal off syntax
say charout('STDERR', 'x')
```

```output
abc0
93.958
93.958
0
```

r[bif.charout.std.halt]
A halt that a signal asks for while CHAROUT or LINEOUT waits for room in a
standard output that is a pipe, as one whose reader reads nothing, ends the
write as one that fails, as in ooRexx: CHAROUT answers the count of all its
characters and LINEOUT 1, the state is `ERROR` with the system's reason for the
interrupted write, and the HALT is the condition of the clause that wrote, as
in ooRexx. A `CALL ON HALT` handler runs as that clause ends, ahead of a `CALL
ON NOTREADY` handler, and a `SIGNAL ON HALT` trap, or none, ends the clause
once the NOTREADY is raised. A write that a halting signal comes during, and
that completes as the output makes room, answers 0, and its clause takes the
HALT too, as in ooRexx. Where a `SIGNAL ON NOTREADY` trap takes the
NOTREADY, the HALT comes in the first clause that its SIGNAL reaches. That holds
for the methods of `.OUTPUT` too. A write to a stream object named `STDOUT`,
such as `.STDOUT`'s, takes the halt as any other that a clause's wait asks for
([the rule](r:conc.halt.pending.handlers)), as in ooRexx. How many of the characters reached the pipe is
not specified, and the next write tries the standard output again. A halting
signal ends a write to the standard error in the same way, where ooRexx goes on
waiting (Deviation 10): CHAROUT and LINEOUT to `STDERR`, the methods of
`.ERROR`, and the trace lines and error reports that the interpreter writes
there. A CHAROUT, LINEOUT, method of `.OUTPUT` or `.ERROR`, trace line or error
report that still waits a short time after its write began, how long is not
specified, lets the
other activities run while it waits, as in ooRexx (Deviation 16), and a `halt`
of the activity's message, or one that native code asks for, then ends it as a
signal does, where ooRexx goes on waiting (Deviation 10); a later write of the
program to the same stream waits for it to end. Only a signal ends an error
report's wait, since the code that a `halt` would stop has ended by then. Three kinds
of write to the standard error break off where it takes nothing for half a
second, so a program whose standard error nobody reads ends on Ctrl-C, with the
HALT's code: a write that begins before the activity has taken a HALT that a
signal, a message's `halt` or native code asked for, such as the trace line of the clause that takes it; the `<I<` lines of
the routines and methods that a HALT leaves which no trap takes; and the error
report of such a HALT that a signal asked for. The rest of such a report is not
written. A signal whose HALT the activity has taken, or that another interpreter
instance of the process took, breaks off no later write. Tests show this, since
the write needs a reader outside the program.

## Deviations

r[bif.charout.deviation.40]
CHAROUT to the standard output writes to the stream that SAY writes to. When that is a
pipe or a file, it is buffered and handed over at the points that Deviation 40
names, unless [`rexx -u`](r:env.invocation.unbuffered) or `REXX_UNBUFFERED`
makes it unbuffered, and a write error is reported by the writes after the
hand-over that met it. ooRexx writes each string at once. A stream that a program
makes with `.stream~new('STDOUT')` writes each string at once here too, as
[its rule](r:class.stream.standard.unbuffered) says.

r[bif.charout.deviation.60]
A `'1a'x` at the end of a stream is data like any other character: a write
without a `start` goes after it, and a write at its position replaces it.
ooRexx treats a final `'1a'x` as the end of the file, and a write there
begins at its position.

```rexx
f = 'spec-charout-dev60.tmp'
call sysfiledelete f
call charout f, 'ab' || '1a'x
call charout f
call charout f, 'cd'
call charout f
say c2x(charin(f, 1, 20))
call sysfiledelete f
```

```output
61621A6364
```

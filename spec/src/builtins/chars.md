---
element: CHARS
kind: builtin
syntax: "CHARS([name])"
ansi: "9.7.3"
rexxref: "Functions > Built-in Functions > CHARS (Characters Remaining)"
---

# CHARS

CHARS answers how many characters a [stream](r:bif.index.stream.name) has left
to read. It reads nothing and moves nothing.

## Arguments

r[bif.chars.args]
`name` is a [string](r:conv.string.null) that names the stream; when it is
omitted or null, the [standard input](r:bif.index.stream.std) is asked. CHARS
is not a [String method](r:class.string.builtins). It takes one argument at
the most, by the [call rules](r:bif.index.call.too-many), and none is
required.

```rexx
f = 'spec-chars-args.tmp'
call sysfiledelete f
call charout f, 'abc'
call charout f
say chars(f) chars(f, )
signal on syntax name a
say chars(f, 1)
a: say condition('o')~code
signal on syntax name b
say chars(f, , 1)
b: say condition('o')~code
call sysfiledelete f
```

```output
3 3
40.4
40.4
```

## The result

r[bif.chars.result]
For a file, CHARS answers the number of characters from the read position to
the end of the data, the [line ends](r:bif.index.stream.line-end) among them.
It is 0 when no character is left. The answer is
[written as a count](r:bif.index.count.answer), and whether it is a new
object is [not specified](r:bif.index.count.answer.deviation.4).
Characters written to the stream are counted as soon as they are written, if
the read position is not past them.

```rexx
f = 'spec-chars-result.tmp'
call sysfiledelete f
call charout f, 'ab' || '0d0a'x || 'cd'
say chars(f)
say charin(f, , 2) chars(f)
call charout f, 'e'
say chars(f) '['charin(f, 7, 0)']' chars(f)
call sysfiledelete f
```

```output
6
ab 4
5 [] 1
```

r[bif.chars.missing]
A name that cannot be opened for reading, a file that does not exist or a
directory for example, has no characters: CHARS answers 0, raises
[NOTREADY](r:bif.index.stream.notready) and creates no file. CHARS raises no
condition at the end of the data.

```rexx
n = 0
call on notready name nr
x = chars('spec-chars-nofile.tmp')
say x n (stream('spec-chars-nofile.tmp', 'c', 'query exists') == '')
f = 'spec-chars-end.tmp'
call sysfiledelete f
call charout f, 'a'
call charout f
x = charin(f)
x = chars(f)
say x n
x = chars('.')
say x n
call sysfiledelete f
exit
nr: n = n + 1
return
```

```output
0 1 1
0 1
0 2
```

## Transient streams

r[bif.chars.transient]
On a [transient stream](r:bif.index.stream.transient), CHARS answers 1 when a
character waits to be read and 0 when none does, and a character it finds
stays for the next read. The standard input and a terminal are asked as they
stand: with no character waiting, the answer is 0 at once. On a Unix-like
system, any other transient stream, such as a
[named pipe](r:bif.index.stream.transient.named), waits for a character, and
answers 1 when one arrives and 0 when its input ends first. Whether it waits
on other systems is not specified. A stream that opened a named pipe by its
name holds it open for writing too, so its input does not end while the
stream is open, and CHARS waits until a character comes. A HALT that a
signal asks for ([the host's request](r:conc.halt.signal)) ends the wait:
CHARS answers 0, the HALT is taken at the end of the clause that waited, and
CHARS and LINES answer 0 without waiting until the next read of the stream.
A HALT that native code asks for of every activity, or with
[`RexxSetHalt`](r:native.threads.named) of the waiting one, and one that
[`halt`](r:conc.halt.sent) sends to the message the waiting activity runs end
the wait in the same way (Deviation 10). The other activities run while CHARS
waits. The examples of this book run with an empty standard input.

```rexx
f = 'spec-chars-transient.tmp'
address system 'rm -f' f '; mkfifo' f
address system '(sleep 0.3; printf ab) >' f '&'
say chars(f) charin(f) chars(f) charin(f)
say chars() chars('stdin')
call stream f, 'c', 'close'
address system 'rm -f' f
```

```output
1 a 1 b
0 0
```

> **Note.** The program opens the named pipe by asking CHARS, and the command
> writes to it only after a pause, so the first CHARS waits for `a`.

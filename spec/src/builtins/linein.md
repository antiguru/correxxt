---
element: LINEIN
kind: builtin
syntax: "LINEIN([name] [, [line] [, count]])"
ansi: "9.7.4"
rexxref: "Functions > Built-in Functions > LINEIN (Line Input)"
deviations: [274]
---

# LINEIN

LINEIN reads a line from a [stream](r:bif.index.stream.name) and answers it
without its [line end](r:bif.index.stream.line-end). It reads from the
stream's read position, which a `line` argument can set first to the start of
a given line, and its `count` of 0 turns the read into a positioning.

## Arguments

r[bif.linein.args]
`name` is a [string](r:conv.string.null) that names the stream; when it is
omitted or null, the [standard input](r:bif.index.stream.std) is read. `line`
is a line number, and `count` a count: both are [whole-number
arguments](r:bif.index.stream.args) whose [value](r:bif.index.stream.value)
the stream rules give, the line number a [valid
start](r:bif.index.stream.start). LINEIN is not a [String
method](r:class.string.builtins). It takes three arguments at the most, by the
[call rules](r:bif.index.call.too-many), and none is required.

```rexx
f = 'spec-linein-args.tmp'
call sysfiledelete f
call lineout f, 'one'
call lineout f, 'two'
call lineout f
say linein(f, 2, ) linein(f, 2, 0)'|' linein(f, 1)
signal on syntax name a
say linein(f, 1, 1, 1)
a: say condition('o')~code
signal on syntax name b
say linein(f, 'x')
b: say condition('o')~code
signal on syntax name c
say linein(f, 0)
c: say condition('o')~code
call sysfiledelete f
```

```output
two | one
40.4
40.12
40.14
```

r[bif.linein.count]
`count` is 0 or 1, and 1 when it is omitted. A count of 1 reads a line and a
count of 0 [reads nothing](r:bif.linein.zero). A `count` that is greater than 1
or negative raises `SYNTAX 40.904`, before the stream is looked at, as [the
stream rule](r:bif.index.stream.args) says. A call whose `line` is also in error
raises the error of one of them, as [the precedence
rule](r:conv.error.precedence) says.

```rexx
f = 'spec-linein-count.tmp'
call sysfiledelete f
call lineout f, 'one'
call lineout f
signal on syntax name a
say linein(f, 1, 2)
a: say condition('o')~code
signal on syntax name b
say linein(f, 0, 2)
b: say wordpos(condition('o')~code, '40.904 40.14') > 0
signal on syntax name c
say linein(f, 1, -1)
c: say condition('o')~code
say linein(f, , 1) linein(f, 1, '1.0')
call sysfiledelete f
```

```output
40.904
1
40.904
one one
```

## The result

r[bif.linein.result]
LINEIN returns the characters from the read position up to the end of the
line, without the [line end](r:bif.index.stream.line-end), and moves the read
position to the start of the next line. A line of no characters is returned
as the null string and raises no condition. A line that ends the data without
a line end is returned whole and raises none either; the call after it finds
no line.

```rexx
f = 'spec-linein-result.tmp'
call sysfiledelete f
call charout f, 'a' || '0a'x || '0a'x || 'c d' || '0d0a'x || 'e' || '0d'x || 'f'
call charout f
n = 0
call on notready name nr
do 4
  x = linein(f)
  say length(x) c2x(x) n
end
x = linein(f)
say length(x) c2x(x) n
call sysfiledelete f
exit
nr: n = n + 1
return
```

```output
1 61 0
0  0
3 632064 0
3 650D66 0
0  1
```

> **Note.** The fourth line is `e`, a carriage return and `f`: the carriage
> return has no line feed after it, so the line does not end there.

r[bif.linein.partial]
A line that a read of characters has begun is read from where that read
stopped: LINEIN returns the rest of the line, and the read position moves to
the start of the next line.

```rexx
f = 'spec-linein-partial.tmp'
call sysfiledelete f
call lineout f, 'abcdef'
call lineout f, 'ghi'
call lineout f
say charin(f, , 2) linein(f) linein(f)
say charin(f, 9, 1) linein(f)
call sysfiledelete f
```

```output
ab cdef ghi
h i
```

r[bif.linein.line]
When `line` is given, LINEIN first sets the read position to the start of
line number `line`, the first line of the stream being line 1, and then
reads as it would without it. A line number is counted from the start of the
stream, so it names the same line wherever the read position was.

```rexx
f = 'spec-linein-line.tmp'
call sysfiledelete f
do i = 1 to 4
  call lineout f, 'line' i
end
call lineout f
say linein(f, 3) linein(f) linein(f, 1) linein(f, 2)
say linein(f, 4) linein(f, 1)
call sysfiledelete f
```

```output
line 3 line 4 line 1 line 2
line 4 line 1
```

r[bif.linein.zero]
When `count` is 0, LINEIN reads nothing and returns the null string. If
`line` is given, it still sets the read position to the start of that line;
the next read goes on from there. A `line` that the stream does not have puts
the read position at the end of the data and raises no condition.

```rexx
f = 'spec-linein-zero.tmp'
call sysfiledelete f
call lineout f, 'ab'
call lineout f, 'cd'
call lineout f, 'ef'
call lineout f
n = 0
call on notready name nr
say '['linein(f, 3, 0)']' charin(f, , 2) '['linein(f, 2, 0)']' linein(f)
say '['linein(f, , 0)']' linein(f)
x = linein(f, 9, 0)
say '[' || x || ']' n chars(f)
call sysfiledelete f
exit
nr: n = n + 1
return
```

```output
[] ef [] cd
[] ef
[] 0 0
```

## The end of the data

r[bif.linein.end]
When `count` is 1 and the read position is at the end of the data, or `line`
names a line that the stream does not have, LINEIN returns the null string and
raises [NOTREADY](r:bif.index.stream.notready). The text after a final line
end is not a line: line `n + 1` of a stream of `n` lines is such a line
number, whether or not the last line has a line end. A stream with no
characters has no line. The read position is then at the end of the data.

```rexx
f = 'spec-linein-end.tmp'
call sysfiledelete f
call lineout f, 'only'
call lineout f
n = 0
call on notready name nr
x = linein(f)
say '[' || x || ']' n
x = linein(f)
say '[' || x || ']' n
x = linein(f, 2)
say '[' || x || ']' n
x = linein(f, 99)
say '[' || x || ']' n chars(f)
x = linein(f, 1)
say '[' || x || ']' n
call charout f
call sysfiledelete f
call charout f
x = linein(f)
say '[' || x || ']' n chars(f)
call charout f
call sysfiledelete f
call charout f, 'p' || '0a'x || 'q'
call charout f
x = linein(f, 3)
say '[' || x || ']' n
call sysfiledelete f
exit
nr: n = n + 1
return
```

```output
[only] 0
[] 1
[] 2
[] 3 0
[only] 3
[] 4 0
[] 5
```

r[bif.linein.missing]
A name that cannot be opened for reading, a file that does not exist or a
directory for example, has no lines: LINEIN returns the null string and raises
NOTREADY, and creates no file. Its `line` and its `count` are checked all
the same, as [the stream rule](r:bif.index.stream.args) says.

```rexx
n = 0
call on notready name nr
x = linein('spec-linein-nofile.tmp')
say '[' || x || ']' n
x = linein('spec-linein-nofile.tmp', 1, 1)
say '[' || x || ']' n
x = linein('.', 1)
say '[' || x || ']' n
say stream('spec-linein-nofile.tmp', 'c', 'query exists') == ''
signal on syntax name a
say linein('spec-linein-nofile.tmp', 1, 2)
a: say condition('o')~code
signal on syntax name b
say linein('spec-linein-nofile.tmp', 0)
b: say condition('o')~code
exit
nr: n = n + 1
return
```

```output
[] 1
[] 2
[] 3
1
40.904
40.14
```

r[bif.linein.stdin]
Without a `name`, LINEIN reads a line of the standard input. At the end of the
input it returns the null string and raises
[NOTREADY](r:bif.index.stream.notready).

```rexx
call on notready name nr
x = linein()
say '[' || x || ']' '[' || linein('', , 0) || ']'
exit
nr: say 'notready' condition('d')
return
```

```output
notready STDIN
[] []
```

r[bif.linein.stdin.halt]
A HALT that a signal asks for ([the host's
request](r:conc.halt.signal)) ends a LINEIN that waits for a line of the
standard input: LINEIN answers the null string and raises NOTREADY and HALT, as
in ooRexx, through `.INPUT` too. Where a `SIGNAL ON NOTREADY` trap takes the
NOTREADY, the HALT comes in the first clause that its SIGNAL reaches. A read
through a stream object named `STDIN`, such as `.STDIN`'s, takes the halt as any
other that a clause's wait asks for ([the rule](r:conc.halt.pending.handlers)),
as in ooRexx. The part of the line that had come stays for the next read of the
standard input, which returns it first (Deviation 10). ooRexx loses it, and its
next LINEIN fails too, answering the null string with NOTREADY and the state
`ERROR:4`, so that the rest of that line is lost as well. A HALT that native
code asks for of every activity, or with
[`RexxSetHalt`](r:native.threads.named) of the waiting one, ends the wait in
the same way, and so does one that `halt` sends to the message the activity
runs (Deviation 10).

r[bif.linein.transient]
On a [transient stream](r:bif.index.stream.transient) that is not the standard
input, such as a [named pipe](r:bif.index.stream.transient.named), LINEIN
waits until a line end arrives or the input ends. A HALT that a signal asks for
([the host's request](r:conc.halt.signal)) ends the wait as a read that fails:
LINEIN answers the null string, leaves the state `ERROR` with the system's
reason for the interrupted read, and raises NOTREADY, and the HALT is taken at
the end of the clause that waited. The part of the line that had come is kept
for the next read of the stream, which returns it first, and CHARS and LINES
count it (Deviation 10). A HALT that `halt` sends to the message the waiting
activity runs, and one that native code asks for of every activity, or with
[`RexxSetHalt`](r:native.threads.named) of the waiting one, end the wait in the
same way (Deviation 10). The other
activities run while LINEIN waits, and another activity's `CLOSE` of the same
stream waits until the read has answered.

## Deviations

r[bif.linein.deviation.274]
The record length of a stream can be larger than the memory the interpreter can
take. Where the file ends in such a record, LINEIN answers the characters of it
that the file holds, as for any other record length, and raises NOTREADY
(Deviation 274). ooRexx raises `SYNTAX 5` there.

```rexx
f = 'spec-linein-memory.tmp'
call sysfiledelete f
call charout f, 'hello'
call charout f
say stream(f, 'c', 'open read binary reclength 99999999999')
signal on syntax
say linein(f) stream(f, 'd')
call charout f
call sysfiledelete f
exit
syntax:
say 'SYNTAX' condition('o')~code
call charout f
call sysfiledelete f
```

```output
READY:
hello NOTREADY:EOF
```

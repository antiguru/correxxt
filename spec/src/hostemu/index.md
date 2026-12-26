---
element: "hostemu"
kind: chapter
rexxref: "ooRexx Extensions Library Reference > Host Emulator (HostEmu)"
deviations: [262]
---

# The hostemu library

The `hostemu` library adds the command environment `HostEmu`. It has four of the
commands that Rexx programs on a mainframe use: `EXECIO` moves lines between a file
and a stem or the queue, `HI` halts the program, and `TS` and `TE` turn tracing on
and off.

## The environment

r[hostemu.index.load]
A program loads the library with `::requires "hostemu" LIBRARY`, or with another
of the ways to [load a library](r:dir.requires.library). From then on commands
can be addressed to `HostEmu`, a name whose case doesn't matter, and before that
nothing answers them. A command answers its return code as `RC`. The environment
takes no redirection, so an `ADDRESS` instruction with `WITH` raises `SYNTAX
98.921`.

```rexx
trace off
address HostEmu 'te'
say 'before' rc
call RxFuncAdd 'unused', 'hostemu', 'unused'
address hostemu 'te'
say 'after' rc
signal on syntax
address hostemu 'te' with output stem lines.
syntax: say condition('o')~code
```

```output
before 30
after 0
98.921
```

r[hostemu.index.syntax]
A command is made of words with blanks between them, in any case. A name of a
file or stem that is one of the words of the commands, or begins with another
character than a letter of the alphabet, a digit or a backslash, has to be in
double quotes, and so has a name with a blank in it. Every character other than
a blank belongs to the word that it follows, also a parenthesis or a tab. Where
a word would begin with a character that no word can begin with, or with a quote
that is never closed, the command ends. A command that is not understood changes
nothing, answers `24` and raises `ERROR`. Whether a message about it goes to the
standard error stream, and what it says, is unspecified.

```rexx
call lineout 'data.txt', 'a line'
call lineout 'data.txt'
trace off
address hostemu
do command over 'EXECIO * DiskR data.txt (Stem found. Finis', -
    'execio * diskr "./data.txt"(stem found. finis', -
    'execio * diskr ./data.txt (stem found. finis', -
    'execio * diskr data.txt(stem found. finis', -
    'execio * diskr data.txt (finis)', -
    'execio * diskr data.txt (finis stem found. ) more', 'te now', 'help'
  drop found.
  command
  say rc~left(3) found.0~left(8) command
end
call SysFileDelete 'data.txt'
::requires "hostemu" LIBRARY
```

```output
0   1        EXECIO * DiskR data.txt (Stem found. Finis
0   1        execio * diskr "./data.txt"(stem found. finis
24  FOUND.0  execio * diskr ./data.txt (stem found. finis
24  FOUND.0  execio * diskr data.txt(stem found. finis
24  FOUND.0  execio * diskr data.txt (finis)
0   1        execio * diskr data.txt (finis stem found. ) more
24  FOUND.0  te now
24  FOUND.0  help
```

## EXECIO

r[hostemu.index.execio]
`EXECIO` takes the number of lines, or `*` for all of them, `DISKR` to read or
`DISKW` to write, the name of the file and, after an opening parenthesis,
options in any order, each at most once. `STEM` and a name stand for the
variables that the name followed by 1, 2 and so on gives, and by 0 for their
number. The name of a stem has its period, and without one the variables are
simple ones. Without `STEM`, the lines come from the session queue or go to it.
`FINIS` closes the file after the command. `DISKW` has no other options.

```rexx
line.1 = 'one'
line.2 = 'two'
line.3 = 'three'
line.0 = 3
address hostemu
'execio * diskw data.txt (finis stem line.'
say rc
'execio 2 diskr data.txt (stem got. finis'
say rc got.0 got.1 got.2 got.3
'execio 1 diskr data.txt (stem plain finis'
say rc plain0 plain1
'execio * diskr data.txt (finis'
say rc queued()
parse pull line
say line
'execio 1 diskw data.txt (finis'
say rc queued() linein('data.txt')
pull
call stream 'data.txt', 'c', 'close'
call SysFileDelete 'data.txt'
::requires "hostemu" LIBRARY
```

```output
0
0 2 one two GOT.3
0 1 one
0 3
one
0 1 two
```

r[hostemu.index.read]
`DISKR` reads from the line that is next in the file. A number after the name of
the file says at which line to begin, where 1 is the next one, so it counts from
the start only in a file that was not open. A file that the program may not write
can be read. A line loses its line end. If fewer
lines than asked for are left, `RC` is 2, and with `*` it is 0. The lines go to
the end of the queue with `FIFO`, as without an option, and to its head with
`LIFO`. With `SKIP` they go nowhere, and a stem is left as it is.

```rexx
do n = 1 to 7
  call lineout 'data.txt', n
end
call lineout 'data.txt'
address hostemu
'execio 1 diskr data.txt 2 (stem got.'
say rc got.0 got.1
'execio 1 diskr data.txt 2 (stem got.'
say rc got.0 got.1
'execio 1 diskr data.txt (skip stem got.'
say rc got.0 got.1
'execio 9 diskr data.txt (lifo finis'
say rc queued()
do queued()
  parse pull line
  say line
end
call SysFileDelete 'data.txt'
::requires "hostemu" LIBRARY
```

```output
0 1 2
0 1 4
0 1 4
2 2
7
6
```

r[hostemu.index.write]
`DISKW` makes the file, or empties it if it is there and not open. IBM's TSO/E
replaces it too, unless it is allocated to be added to, and CMS writes behind its
last line instead. From then until it is closed each `DISKW` writes behind the last
one. Without a line to write it [leaves a file that is not open
alone](r:hostemu.index.deviation.262), whatever the count is. With a stem and `*`,
the number of lines is the one that the value of index 0 begins with, or 0 if it
begins with none. Without a stem, the lines are taken from the queue, and `RC` is 0
also when it has fewer than asked for.

```rexx
line. = 'x'
queue 'from the queue'
address hostemu
'execio 1 diskw data.txt (stem line.'
'execio 5 diskw data.txt (finis'
say rc queued() charin('data.txt', 1, 100)~changeStr(.endOfLine, '|')
call stream 'data.txt', 'c', 'close'
'execio 1 diskw data.txt (finis stem line.'
say charin('data.txt', 1, 100)~changeStr(.endOfLine, '|')
call stream 'data.txt', 'c', 'close'
call SysFileDelete 'data.txt'
::requires "hostemu" LIBRARY
```

```output
0 0 x|from the queue|
x|
```

r[hostemu.index.open]
A file stays open until a command with `FINIS` names it, and all commands of the
program that name it move on in it, those of other programs that it calls and
other activities included. Which file is meant is decided by the name as it is
written, so `data.txt` and `./data.txt` are two open files. `DISKR` and `DISKW`
share the position in a file. After a read, `DISKW` replaces what comes next. A
count of 0 with `FINIS` only closes the file. Once a read has met the end of the
file, there is nothing more to read until the file is closed, also when the file
has grown.

```rexx
do n = 1 to 4
  call lineout 'data.txt', n
end
call lineout 'data.txt'
address hostemu
'execio 1 diskr data.txt (stem got.'
'execio 1 diskr "./data.txt" (stem other. finis'
line.1 = 'B'
'execio 1 diskw data.txt (stem line.'
'execio * diskr data.txt (stem rest.'
say got.1 other.1 rest.0 rest.1
'execio 0 diskr data.txt (finis'
say rc charin('data.txt', 1, 100)~changeStr(.endOfLine, '|')
call stream 'data.txt', 'c', 'close'
call SysFileDelete 'data.txt'
::requires "hostemu" LIBRARY
```

```output
1 1 2 3
0 1|B|3|4|
```

```rexx
address hostemu
call lineout 'data.txt', 'one'
call stream 'data.txt', 'c', 'close'
'execio * diskr data.txt (stem got.'
say rc got.0
line.1 = 'two'
'execio 1 diskw data.txt (stem line.'
call lineout 'data.txt', 'three'
call stream 'data.txt', 'c', 'close'
'execio * diskr data.txt (finis stem got.'
say rc got.0
'execio * diskr data.txt (finis stem got.'
say rc got.0
call SysFileDelete 'data.txt'
::requires "hostemu" LIBRARY
```

```output
0 1
0 0
0 3
```

r[hostemu.index.fail]
A file that can't be opened answers `24` and raises `FAILURE`. If a name that
the stem gives can't be that of a variable, or if a variable to write has no
value, `RC` is 2008 and no condition is raised. The lines before the fault have
been read or written then, and `FINIS` closes the file. A name of a stem with
more than 250 characters answers 2008 before the file is opened.

```rexx
trace off
address hostemu
signal on failure
'execio 1 diskr "no such file"'
failure: say condition('c') rc
line.1 = 'one'
line.0 = 3
'execio * diskw data.txt (finis stem line.'
say rc .rs linein('data.txt') lines('data.txt')
call stream 'data.txt', 'c', 'close'
'execio 1 diskr data.txt (finis stem 1.'
say rc
call SysFileDelete 'data.txt'
'execio 1 diskw data.txt (finis stem' copies('x', 250)'.'
say rc .File~new('data.txt')~exists
::requires "hostemu" LIBRARY
```

```output
FAILURE 24
2008 0 one 0
2008
2008 0
```

r[hostemu.index.fail.write]
When the file cannot take what `DISKW` writes, the command ends, `RC` is 100 and the
system's error number, such as 128 on a full disk where `ENOSPC` is 28, and no
condition is raised. How much has been written then is not specified. The lines that
the command has not taken from the queue stay there; how many it has taken is not
specified.

```rexx
line.1 = 'one'
address hostemu
'execio 1 diskw "/dev/full" (finis stem line.'
say rc .rs
::requires "hostemu" LIBRARY
```

```output
128 0
```

r[hostemu.index.lines]
A line has any length and any characters but a line end, `'00'x` among them, when it is
read and when it is written. The number of lines and that of the line to begin at have
no limit. `SKIP` leaves the queue alone also together with `LIFO`.

```rexx
line.1 = 'a' || '00'x || 'b'
line.2 = copies('x', 200000)
address hostemu
'execio 2 diskw data.txt (finis stem line.'
'execio 4294967298 diskr data.txt (finis stem got.'
say rc got.0 got.1~c2x got.2~length
'execio 1 diskr data.txt 4294967297 (finis stem got.'
say rc got.0
'execio 1 diskr data.txt (skip lifo finis'
say rc queued()
call SysFileDelete 'data.txt'
::requires "hostemu" LIBRARY
```

```output
2 2 610062 200000
2 0
0 0
```

r[hostemu.index.deviation.262]
`EXECIO` does its work in the following cases where ooRexx's loses data or
hides an error. `DISKW` with a count of 0, or with no line in
the queue or the stem to write, does nothing to a file that is not open, where
ooRexx makes or empties it. A read that fails raises `FAILURE` and answers `103`, and ooRexx takes it for
the end of the file; the lines before it have been read then, and index 0 of a stem
has their number. The example is not run on ooRexx.

```rexx
line.1 = 'one'
address hostemu
'execio 1 diskw data.txt (finis stem line.'
'execio 0 diskw data.txt (finis'
say rc (.File~new('data.txt')~length > 0)
'execio 0 diskw new.txt'
say rc .File~new('new.txt')~exists
line.0 = 0
'execio * diskw data.txt (finis stem line.'
'execio * diskw data.txt (finis'
say rc (.File~new('data.txt')~length > 0)
'execio 2 diskw data.txt (finis'
say rc (.File~new('data.txt')~length > 0)
drop line.
'execio 2 diskw data.txt (finis stem line.'
say rc (.File~new('data.txt')~length > 0)
call SysFileDelete 'data.txt'
::requires "hostemu" LIBRARY
```

```output
0 1
0 0
0 1
0 1
2008 1
```

## Halting and tracing

r[hostemu.index.immediate]
`HI`, `TS` and `TE` take nothing after them. `HI` halts the program that issues
it: `HALT` is raised at the end of the clause. `TS` turns interactive tracing of
results on for the running routine, as [`TRACE
?R`](r:instr.trace.form.interactive) does, from its next clause on, and `TE`
turns tracing off, as `TRACE O` does.

```rexx
trace n
address hostemu
'te'
say rc trace()
signal on halt
'hi'
say 'not reached'
halt: say condition('c') rc
::requires "hostemu" LIBRARY
```

```output
0 O
HALT 0
```

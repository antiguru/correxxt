---
element: "SysCreateEventSem"
kind: function
syntax: "SysCreateEventSem([name], [reserved]); SysOpenEventSem(name); SysPostEventSem(handle); SysResetEventSem(handle); SysWaitEventSem(handle, [timeout]); SysCloseEventSem(handle); SysPulseEventSem(handle)"
deviations: [20, 43, 158, 299, 300]
rexxref: "Deprecated Rexx features > RexxUtil Semaphore functions"
---

# The event semaphore functions

The functions SysCreateEventSem, SysOpenEventSem, SysPostEventSem,
SysResetEventSem, SysWaitEventSem and SysCloseEventSem make and use an event
semaphore, a counter of posts that an activity can wait on. They are
deprecated; [the EventSemaphore class](../classes/eventsemaphore.md) takes
their place, and differs from them: one post of an object of the class ends
the wait of every activity that waits and stays until it is reset, and one
post of these functions ends one wait. [The mutex semaphore
functions](sysmutexsem.md) work the same way for a lock.

A semaphore is named by its handle, a string of digits that the function that
made it answers. Every function that takes a handle takes it as its first
argument, and answers `0` when it did what it was asked; the other numbers
that a function answers are listed with it.

## Making one

r[util.syseventsem.create]
SysCreateEventSem makes an event semaphore of its
own, with no post, and answers its handle: a whole number above 0, different
from the handle of every other semaphore that is still open. It does so when
its first argument is omitted, as in `SysCreateEventSem()` and
`SysCreateEventSem(,1)`. Its second argument is not used: it may be any
string, and an object that has no string value raises `SYNTAX 88.909`, as [the
argument rule](r:util.index.args) says. A third argument raises `SYNTAX
88.922`. When the first argument is the null string, or an object whose string
value it is, no semaphore is made and the call answers the null string. A
first argument that is a string other than the null string, or an object whose
string value is such a string, is a name, and asks for a semaphore that other
programs can open, which [Deviation 43](r:util.syseventsem.deviation.43) says
is refused. A first argument that is an object with no string value, as `.nil`
is, raises `SYNTAX 88.909`; the third example shows it. Which handle a call answers is not specified. When an argument past the last one comes with an omitted or wrong argument, [the precedence rule](r:conv.error.precedence) says which error is raised.

```rexx
numeric digits 20
h1 = SysCreateEventSem()
h2 = SysCreateEventSem(, 1)
h3 = SysCreateEventSem(,)
h4 = SysCreateEventSem(, 'x')
say datatype(h1, 'W') (h1 > 0) datatype(h4, 'W') (h4 > 0)
say (h1 \= h2) (h1 \= h3) (h1 \= h4) (h2 \= h3) (h2 \= h4) (h3 \= h4)
say '['SysCreateEventSem('')']' '['SysCreateEventSem('', 1)']' '['SysCreateEventSem('', 'x')']'
say '['SysCreateEventSem(.mutablebuffer~new)']'
say SysWaitEventSem(h1, 20)
signal on syntax name e
say SysCreateEventSem('', 1, 2)
e: say condition('o')~code
do h over .array~of(h1, h2, h3, h4)
  call SysCloseEventSem h
end
```

```output
1 1 1 1
1 1 1 1 1 1
[] [] []
[]
121
88.922
```

```rexx
signal on syntax name e
say SysCreateEventSem(, .nil)
e: say condition('o')~code
```

```output
88.909
```

```rexx
call try "SysCreateEventSem(.nil)"
call try "SysCreateEventSem(.object~new)"
call try "SysCreateEventSem(.nil, 1)"
exit
try:
  signal on syntax name e
  interpret 'say' arg(1)
  return
e: say condition('o')~code
  return
```

```output
88.909
88.909
88.909
```

## Posting, resetting and waiting

r[util.syseventsem.post]
SysPostEventSem adds one post to the semaphore and answers `0`. The posts are
counted: a semaphore that has been posted three times lets three waits end,
and a fourth wait finds none. A post that nobody waits for is kept until a
wait uses it or SysResetEventSem discards it.

```rexx
h = SysCreateEventSem()
do 3
  say SysPostEventSem(h)
end
say SysWaitEventSem(h, 20) SysWaitEventSem(h, 20) SysWaitEventSem(h, 20) SysWaitEventSem(h, 20)
say SysPostEventSem(h)
say SysWaitEventSem(h, 20) SysWaitEventSem(h, 20)
call SysCloseEventSem h
```

```output
0
0
0
0 0 0 121
0
0 121
```

r[util.syseventsem.reset]
SysResetEventSem discards every post that the semaphore holds and answers `0`,
whether it held posts or not; for a handle that names no open semaphore it
answers `6` ([Deviation 158](r:util.syseventsem.deviation.158)). A wait that follows it finds none.

```rexx
h = SysCreateEventSem()
say SysResetEventSem(h)
call SysPostEventSem h
call SysPostEventSem h
say SysResetEventSem(h) SysWaitEventSem(h, 20)
call SysPostEventSem h
say SysWaitEventSem(h, 20) SysResetEventSem(h) SysResetEventSem(h) SysWaitEventSem(h, 20)
call SysCloseEventSem h
```

```output
0
0 121
0 0 0 121
```

r[util.syseventsem.wait]
SysWaitEventSem uses up one post and answers `0`, or answers `121` when the
`timeout` passed without a post to use. `timeout` is a number of milliseconds,
a whole number from `-2147483648` to `2147483647`, read as [the whole-number
rule](r:util.index.whole) says; a value that is not a number or is outside
that range raises `SYNTAX 88.907`, as does a fraction. An object that is not a
string is read by the string that its `STRING` method answers, as for a
handle. A `timeout` that is `0` or omitted sets no limit: the wait ends only
when a post is there. A `timeout` above `0` is a limit, and the call does not
answer `121` before at least that long has gone by; how much longer it takes
is not specified. A `timeout` below `0` makes the call answer `0` at once,
without a wait and without using a post, whether the semaphore has one or not,
for any handle whose number names an open semaphore of either kind, however the
number is written (with blanks, a sign or a decimal part); a handle whose number
names no open semaphore answers `6`.
A wait that a HALT ends ([the rule for the waits a HALT
ends](r:conc.halt.deviation.10)) ends at once without using a post: with no
limit it answers `0`, as ooRexx's does when a signal ends it, and with a limit
it answers `121`, as a wait whose time ran out does. The clause that made the
call finishes with that answer before the HALT is taken.

```rexx
numeric digits 20
h = SysCreateEventSem()
call time 'R'
say SysWaitEventSem(h, 120) (time('E') >= 0.12)
say SysWaitEventSem(h, -1) SysWaitEventSem(h, -2147483648) SysWaitEventSem(h, '-5')
call SysPostEventSem h
say SysWaitEventSem(h, -1) SysWaitEventSem(h, 20) SysWaitEventSem(h, 20)
call SysPostEventSem h
call SysPostEventSem h
say SysWaitEventSem(h, 0) SysWaitEventSem(h, 2147483647) SysWaitEventSem(h, 20)
say SysWaitEventSem(h, '1.00000000000000000001')
call try "SysWaitEventSem(h, 'x')"
call try "SysWaitEventSem(h, '')"
call try "SysWaitEventSem(h, 1.5)"
call try "SysWaitEventSem(h, 2147483648)"
call try "SysWaitEventSem(h, -2147483649)"
call try "SysWaitEventSem(h, '1.0000000000000000001')"
call try "SysWaitEventSem(h, .nil)"
numeric digits 3
call try "SysWaitEventSem(h, 1000.4)"
numeric digits 20
call try "SysWaitEventSem(h, 1, 2)"
m = SysCreateMutexSem()
call SysCloseEventSem h
say SysWaitEventSem(h, -1) SysWaitEventSem(h) SysWaitEventSem(m, -1),
  SysWaitEventSem(' 'm'.0', -1)
call SysCloseMutexSem m
exit
try:
  signal on syntax name e
  interpret 'say' arg(1)
  return
e: say condition('o')~code
  return
```

```output
121 1
0 0 0
0 0 121
0 0 121
121
88.907
88.907
88.907
88.907
88.907
88.907
88.907
88.907
88.922
6 6 0 0
```

r[util.syseventsem.blocking]
A wait that has to wait suspends the activity that made it, and the other
activities go on; a post that another activity makes ends it, and the call
answers `0`. Each post ends one wait: when more activities wait than the
semaphore has posts, the others go on waiting, and which of them gets a post
is not specified. In the first example the message that the program starts
waits with no limit, and the program posts. In the second the program posts
twice and then starts three messages that wait for 600 milliseconds: two waits
answer `0` and the third, which no post is left for, answers `121`. (The
concurrency chapter has [the rules for an activity that
waits](r:conc.activities.waiting).)

```rexx
h = SysCreateEventSem()
m = .w~new~start('run', h)
say SysPostEventSem(h)
say m~result
call SysCloseEventSem h
::class w
::method run unguarded
  use arg h
  return 'waited' SysWaitEventSem(h)
```

```output
0
waited 0
```

```rexx
h = SysCreateEventSem()
call SysPostEventSem h
call SysPostEventSem h
r = .array~new
do 3
  r~append(.w~new~start('run', h))
end
res = r[1]~result r[2]~result r[3]~result
say 'zeros' countstr(' 0', ' 'res) 'timeouts' countstr('121', res)
call SysCloseEventSem h
::class w
::method run unguarded
  use arg h
  return SysWaitEventSem(h, 600)
```

```output
zeros 2 timeouts 1
```

## The handle

r[util.syseventsem.handle]
The functions that take a handle read it as a whole number from `0` to
`18446744073709551615`, in the form the creating call answered it. Blanks
around it, a plus sign and a fraction that is only zeros once [the
whole-number rule](r:util.index.whole) has rounded the number are read as the
whole number, but the handle is then another spelling, which names no
semaphore ([Deviation 158](r:util.syseventsem.deviation.158)). A
handle that is missing raises `SYNTAX 88.901`, and one argument too many
raises `SYNTAX 88.922`. A value that is not a whole number or is out of that
range raises `SYNTAX 88.907`: a word, the null string, a negative number, a
number with a fraction and `.nil`. An object that is not a string is read by
the string that its `STRING` method answers, as for `.nil`, so that an object
whose `STRING` answers an open handle names that semaphore; the last example
shows it. When an argument past the last one comes with an omitted or wrong argument, [the precedence rule](r:conv.error.precedence) says which error is raised. A whole number that is not the handle of an open semaphore is answered
as [Deviation 158](r:util.syseventsem.deviation.158) says.

```rexx
h = SysCreateEventSem()
call try "SysPostEventSem()"
call try "SysPostEventSem(h, 1)"
call try "SysPostEventSem('x')"
call try "SysPostEventSem('')"
call try "SysPostEventSem(-1)"
call try "SysPostEventSem(1.5)"
call try "SysPostEventSem(.nil)"
call try "SysPostEventSem(h || ' 1')"
call try "SysPostEventSem(18446744073709551616)"
call try "SysWaitEventSem()"
call try "SysWaitEventSem('x', 1)"
call try "SysWaitEventSem(.nil, 1)"
call try "SysResetEventSem()"
call try "SysResetEventSem(h, 1)"
call try "SysResetEventSem(-1)"
call try "SysCloseEventSem()"
call try "SysCloseEventSem(h, 1)"
call try "SysCloseEventSem('x')"
call try "SysPostEventSem('1.0000000000000000001')"
exit
try:
  signal on syntax name e
  interpret 'say' arg(1)
  return
e: say condition('o')~code
  return
```

```output
88.901
88.922
88.907
88.907
88.907
88.907
88.907
88.907
88.907
88.901
88.907
88.907
88.901
88.922
88.907
88.901
88.922
88.907
88.907
```

```rexx
h = SysCreateEventSem()
call try "SysWaitEventSem(h, .sv~new('10'))"
call try "SysPostEventSem(.sv~new(h))"
call try "SysResetEventSem(.sv~new(h))"
exit
try:
  signal on syntax name e
  interpret 'say' arg(1)
  return
e: say condition('o')~code
  return
::class sv
::method init
  expose v
  use arg v
::method string
  expose v
  return v
```

```output
121
0
0
```

## Closing

r[util.syseventsem.close]
SysCloseEventSem ends the use of a semaphore and answers `0`. It answers `6`
when the semaphore is closed already, and so a second call with the same
handle answers `6`. The other functions answer a closed handle as [Deviation
158](r:util.syseventsem.deviation.158) says.

```rexx
h = SysCreateEventSem()
say SysCloseEventSem(h)
say SysCloseEventSem(h) SysCloseEventSem(h)
```

```output
0
6 6
```

## Opening by name, and pulsing

r[util.syseventsem.open]
SysOpenEventSem takes the name of a semaphore and answers its handle, or `0`
for a name that it cannot open. The name is required: a call without one raises
`SYNTAX 88.901`, a second argument `SYNTAX 88.922`, and an object that has no
string value `SYNTAX 88.909`. The null string is no name of a semaphore, so
that the call answers `0`. A name that is not the null string is refused
([Deviation 43](r:util.syseventsem.deviation.43)). A call with a second
argument and an omitted name, or a name that has no string value, raises the
error of one of them, as [the precedence rule](r:conv.error.precedence) says.

```rexx
call try "SysOpenEventSem()"
call try "SysOpenEventSem(,)"
call try "SysOpenEventSem('', 1)"
call try "SysOpenEventSem(.nil)"
call try "SysOpenEventSem('')"
call try "SysOpenEventSem(.mutablebuffer~new)"
exit
try:
  signal on syntax name e
  interpret 'x =' arg(1)
  say x
  return
e: say condition('o')~code
  return
```

```output
88.901
88.901
88.922
88.909
0
0
```

r[util.syseventsem.pulse]
SysPulseEventSem is not provided. A call, with any arguments, raises `SYNTAX
43.1` as a call of a name that no routine has does, and
[RXFUNCQUERY](r:bif.rxfuncquery.answer) answers `1` for it, where it answers
`0` for the other functions of this page.

```rexx
h = SysCreateEventSem()
call try "SysPulseEventSem(h)"
call try "SysPulseEventSem()"
call try "SysPulseEventSem('x', 1, 2)"
say rxfuncquery('SysPulseEventSem') rxfuncquery('SysPostEventSem') rxfuncquery('SysWaitEventSem')
say rxfuncquery('SysCreateEventSem') rxfuncquery('SysOpenEventSem') rxfuncquery('SysCloseEventSem')
call SysCloseEventSem h
exit
try:
  signal on syntax name e
  interpret 'say' arg(1)
  return
e: say condition('o')~code
  return
```

```output
43.1
43.1
43.1
1 0 0
0 0 0
```

## Deviations

r[util.syseventsem.deviation.20]
A call of SysWaitEventSem that has no limit, and finds no post, while no other
activity or timer of the program can post the semaphore, ends the program at
once, with exit code `120` and a message on the error stream, unless native
code from outside the interpreter can run (Deviation
20). ooRexx waits for ever.

```rexx
say 'before'
h = SysCreateEventSem()
say SysWaitEventSem(h)
say 'after'
```

```output rc=120
before
```

r[util.syseventsem.deviation.43]
A call of SysCreateEventSem with a first
argument that is a string other than the null string, or an object whose
string value is such a string, and a call of SysOpenEventSem with a name of
that kind, end the program at once, with exit code `120` and a message on the
error stream: the semaphore is not made or opened, and nothing that follows
the call runs. ooRexx makes a semaphore of that name that every program of the
system can open, and answers its handle; SysOpenEventSem answers `0` for a
name that no program has made. The first example is a creating call, the
second an opening one.

```rexx
say 'before'
h = SysCreateEventSem('c5zqevent')
say 'after'
```

```output rc=120
before
```

```rexx
say 'before'
h = SysOpenEventSem('c5zqevent')
say 'after'
```

```output rc=120
before
```

r[util.syseventsem.deviation.158]
A whole number that is not the handle of an open semaphore makes every function
of this page and of [the mutex semaphore functions](sysmutexsem.md) that takes
a handle answer `6`, and use no semaphore: the handle of a semaphore that is
closed, a handle that arithmetic has rounded, as the sum `h + 0` of a handle of
thirteen digits is under `NUMERIC DIGITS 9`, and a number that no call
answered. ooRexx answers `6` for these as well. The first example is a rounded
handle and a closed one, the second a number that no call answered.
SysResetEventSem answers `6` for such a handle like the others, as the third
example shows. The handle of an open semaphore of the other kind, a mutex
semaphore's handle given to an event function or an event semaphore's handle
given to a mutex function, is such a number too: the call answers `6` and
changes neither semaphore, as the fourth example shows. ooRexx uses such a
handle as the semaphore it names, so that the call answers `0` and acts on that
semaphore. The spelling of a handle is unspecified: it is a string that carries
the kind of its semaphore and a generation, so that the handle of a closed
semaphore never names a semaphore that is created later. A call answers `6` for
any whole number whose text is not exactly a handle that a create answered and
that is still open, a handle that is spelled again (with a sign, a blank or an
exponent) included. Programs compare the answers of the calls and do not depend
on the text of a handle. The fifth example spells a handle again, and gives the
handle of a closed semaphore after a new one is created: both answer `6` and
change nothing, and the new semaphore is still open. ooRexx reads a handle that
is spelled again as the handle, and the handle of a closed semaphore can name a
semaphore created later.

```rexx
h = SysCreateEventSem()
r = h + 0
say (r \== h) SysPostEventSem(r) SysWaitEventSem(r, 10) SysCloseEventSem(r)
call SysCloseEventSem h
say SysPostEventSem(h) SysWaitEventSem(h, 10)
```

```output alike
1 6 6 6
6 6
```

```rexx
say SysPostEventSem(12345) SysWaitEventSem(12345, 10) SysCloseEventSem(12345)
```

```output alike
6 6 6
```

```rexx
h = SysCreateEventSem()
call SysCloseEventSem h
say SysResetEventSem(h)
```

```output alike
6
```

```rexx
e = SysCreateEventSem()
m = SysCreateMutexSem('')
say SysPostEventSem(m) SysResetEventSem(m) SysCloseEventSem(m)
say SysRequestMutexSem(e, 10) SysReleaseMutexSem(e) SysCloseMutexSem(e)
say SysCloseEventSem(e) SysCloseMutexSem(m)
```

```output
6 6 6
6 6 6
0 0
```

```rexx
h = SysCreateEventSem()
say SysPostEventSem(' ' || h || ' ') SysPostEventSem('+' || h) SysPostEventSem(h || '.0')
say SysPostEventSem(.mutablebuffer~new(h)) SysPostEventSem(h || '.00') SysPostEventSem(h || '.00000000000000000001')
say SysWaitEventSem(' ' || h || ' ', 20) SysWaitEventSem('+' || h, 20)
say SysResetEventSem(' ' || h || ' ') SysResetEventSem('+' || h)
say SysCloseEventSem(' ' || h || ' ')
call SysCloseEventSem h
n = SysCreateEventSem()
say SysPostEventSem(h) SysCloseEventSem(h) SysPostEventSem(n)
```

```output
6 6 6
0 6 6
6 6
6 6
6
6 6 0
```

r[util.syseventsem.deviation.299]
The functions of this page and of [the mutex semaphore
functions](sysmutexsem.md) are provided on macOS too, and answer there as the
rules of the two pages say (Deviation 299). ooRexx has none of them on macOS: a
call raises `SYNTAX 43.1`, and RXFUNCQUERY answers `1`.

```rexx
names = 'SysCreateEventSem SysOpenEventSem SysPostEventSem SysResetEventSem',
        'SysWaitEventSem SysCloseEventSem SysCreateMutexSem SysOpenMutexSem',
        'SysRequestMutexSem SysReleaseMutexSem SysCloseMutexSem'
missing = 0
do name over names~makeArray(' ')
  missing += rxfuncquery(name)
end
say missing
```

```output alike
0
```

r[util.syseventsem.deviation.300]
The rules of this page hold on Windows too (Deviation 300). There, an event
semaphore of ooRexx keeps one post at the most, so that a second post before a
wait is lost. A wait whose time ran out answers `258` and not `121`, and a
`timeout` below `0` sets no limit. `SysCreateEventSem('')` makes a semaphore and
answers its handle, and SysPulseEventSem is provided.

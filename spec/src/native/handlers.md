---
element: "Command handlers"
kind: concept
deviations: [324, 329]
---

# Command handlers

Native code may add a command environment of its own: a handler that runs the
commands a program sends to that environment's name. What a command is, and
how its return code and conditions reach the program, is stated for every
environment on [the command page](../instructions/command.md) and [the
command environments page](../environment/commands.md); this page adds what
belongs to a handler that native code adds. The examples use [the fixture
library `specfixture`](index.md#the-fixture-libraries), whose `FxAddHandler`
adds the fixture's handler under a name.

> **Note.** The exits that change how an interpreter does its own work, such as
> reading input or writing output, are given by the program that creates the
> interpreter, and a program run by `rexx` has none that native code can add.
> They have no page here.

r[native.handlers.add]
An environment that native code adds is a command environment of the program
from then on: [ADDRESS](../instructions/address.md) reaches it by its name in
any case, and [`CommandHandler`](../classes/commandhandler.md) lists it, in
capitals, as a [`NativeCommandHandler`](r:class.nativecommandhandler.creation)
of the kind `DIRECT`. A command sent to a name that no environment has raises
FAILURE with the return code `30`, as [the names
rule](r:env.commands.names) says.

```rexx
say .commandhandler~environments~hasIndex('N4ZQ')
call fxaddhandler 'n4zq'
say .commandhandler~environments~hasIndex('N4ZQ')
h = .commandhandler~handler('N4ZQ')
say h~class~id h~name h~kind
address N4ZQ 'rc 3'
say rc
::requires 'specfixture' LIBRARY
```

```output
0
1
NativeCommandHandler N4ZQ DIRECT
3
```

r[native.handlers.answer]
The handler's answer is the return code: a whole number as it is, a string
that is not a number as it is too, and no answer as `0`.

```rexx
call fxaddhandler 'N4ZQ'
address n4zq
'rc 0';     say rc
'rc -2';    say rc
'text abc'; say rc
rc = 'old'
'none';     say rc
::requires 'specfixture' LIBRARY
```

```output
0
-2
abc
0
```

r[native.handlers.condition]
A handler may raise ERROR or FAILURE for the command, with a return code. The
command's return code is then that code, the condition's description is the
command, and the condition is raised as for a command of any environment, so
a `CALL ON` handler runs after the clause.

```rexx
call fxaddhandler 'N4ZQ'
address n4zq
call on error name e
call on failure name f
'error 5';   say 'after' rc
'failure 7'; say 'after' rc
exit
e: say 'ERROR' condition('d') rc; return
f: say 'FAILURE' condition('d') rc; return
::requires 'specfixture' LIBRARY
```

```output
ERROR error 5 5
after 5
FAILURE failure 7 7
after 7
```

r[native.handlers.escalated]
Where `::OPTIONS` turns [a condition that a handler
raises](r:native.handlers.condition) into a SYNTAX error
([rule](r:dir.options.condition)), the error's `ADDITIONAL` holds the
objects that the handler gave: the description, and for ERROR and FAILURE the return
code after it. One that the handler leaves out has an empty place in the array, and is
a null string in the error's message.

```rexx
call fxaddwriter 'N5ZQE'
do command over 'raise=ERROR/told/7', 'raise=ERROR/told', 'raise=ERROR//7', 'raise=ERROR',,
    'raise=FAILURE/told', 'raise=NOTREADY/told', 'raise=NOTREADY', 'raise=NOSTRING',,
    'raise=LOSTDIGITS'
  call one command
end
exit
one:
  signal on syntax
  address n5zqe arg(1)
  return
syntax:
  told = condition('o')
  line = arg(1) '=>' told~code
  do i = 1 to told~additional~size
    if told~additional~hasIndex(i) then line = line '['told~additional[i]']'
    else line = line 'none'
  end
  say line
  return
::requires 'specfixture' LIBRARY
::options error syntax failure syntax notready syntax nostring syntax lostdigits syntax
```

```output
raise=ERROR/told/7 => 98.970 [told] [7]
raise=ERROR/told => 98.970 [told] none
raise=ERROR//7 => 98.970 none [7]
raise=ERROR => 98.970 none none
raise=FAILURE/told => 98.971 [told] none
raise=NOTREADY/told => 98.974 [told]
raise=NOTREADY => 98.974 none
raise=NOSTRING => 98.973 none
raise=LOSTDIGITS => 98.972 none
```

```rexx
x = .commandhandler~register('n6zqe', .n6zqe~new)
signal on syntax
address n6zqe 'go'
syntax: say condition('o')~code condition('o')~additional[2]~class~id
::class n6zqe inherit CommandHandler
::method command
  use arg command, context
  return context~raiseError(.array~of(1))
::options error syntax
```

```output
98.970 Array
```

r[native.handlers.escalated.deviation.329]
The `items` of that array counts the objects that are there. ooRexx counts the empty
places too.

```rexx
call fxaddwriter 'N7ZQE'
signal on syntax
address n7zqe 'raise=ERROR/told'
syntax:
  told = condition('o')~additional
  say told~items told~allItems~items
::requires 'specfixture' LIBRARY
::options error syntax
```

```output
1 1
```

r[native.handlers.context]
The handler receives the name of the environment as the program names it:
the name of an ADDRESS that writes a symbol is in capitals, and the name of an
`ADDRESS VALUE` is as the expression gives it. It may set the variables of the
program that sent the command.

```rexx
call fxaddhandler 'N4ZQ'
address n4zq 'address'; say rc
address value 'n4zq'
'address'; say rc
'var hello'; say rc cmdvar
::requires 'specfixture' LIBRARY
```

```output
N4ZQ
n4zq
0 hello
```

r[native.handlers.redirected]
A handler that takes redirections writes lines to the output and the error of
[ADDRESS ... WITH](r:instr.address.with.using), one at a time or as a buffer that
is split into lines. The target of a stream has each line when the handler's write
returns, so that code which the handler runs can see it, and lines for two targets
arrive in the order in which the handler wrote them. A part line at the end of a
buffer waits for the next write or for the end of the command, and a target that is
also the input has its lines [at the end](r:instr.address.with.same).

```rexx
call fxaddwriter 'N4ZQW'
.local~target = .keeper~new
address n4zqw 'out=one see buffer=two/thr see buffer=ee/four see out=five see',
  with output using (.local~target)
say rc .local~target~lines
::class keeper inherit OutputStream
::attribute lines
::method init
  self~lines = ''
::method lineOut
  use arg line
  self~lines = self~lines line
::method see
  say 'seen' self~lines
::requires 'specfixture' LIBRARY
```

```output
seen  one
seen  one two
seen  one two three
seen  one two three four five
5  one two three four five
```

```rexx
call fxaddwriter 'N8ZQW'
.local~seen = .array~new
address n8zqw 'out=1 err=2 buffer=3/4/ err=5 out=6',
  with output using (.named~new('out')) error using (.named~new('err'))
say .seen~makestring('l', ' ')
::class named inherit OutputStream
::method init
  expose name
  use arg name
::method lineOut
  expose name
  .seen~append(name':'arg(1))
  return 0
::requires 'specfixture' LIBRARY
```

```output
out:1 err:2 out:3 out:4 err:5 out:6
```

r[native.handlers.input]
A handler that takes redirections reads the input a line at a time, or all lines
that are left as one buffer in which each ends with the line end of the system. The
interpreter reads a line from the source only when the handler asks for it, so that
a stream which the handler leaves early stands at the line after the last one read.
What the source is, is settled before the handler runs: a collection gives the items
that it had then, and a stem the tails up to the `stem.0` of that moment, each with
the value that it has when it is read.

```rexx
call fxaddwriter 'N4ZQI'
src = .n4zqs~new
address n4zqi 'out=start in in out=stop' with input using (src) output using (src)
address n4zqi 'rest in' with input using (src) output using (src)
s.0 = 2; s.1 = 'c'; s.2 = 'd'
.local~list = .array~of('a', 'b')
.local~stem = .stem~new
.local~target = .n4zqt~new
address n4zqi 'in see in in' with input using (.local~list) output using (.local~target)
.local~stem = s.
address n4zqi 'in see in in' with input stem s. output using (.local~target)
::class n4zqs inherit InputOutputStream
::method init
  expose n
  n = 0
::method lineIn
  expose n
  n = n + 1
  say 'asked' n
  if n > 4 then raise notready return ''
  return 'line' n
::method lineOut
  say arg(1)
  return 0
::class n4zqt inherit OutputStream
::method lineOut
  say arg(1)
  return 0
::method see
  .local~list[2] = 'changed'
  .local~list~append('more')
  .local~stem[2] = 'changed'
  .local~stem[0] = 3
::requires 'specfixture' LIBRARY
```

```output
asked 1
asked 2
start
in=line 1
in=line 2
stop
asked 3
asked 4
asked 5
rest=line 3/line 4/
in=nothing
in=a
in=b
in=nothing
in=c
in=changed
in=nothing
```

r[native.handlers.input.condition]
A SYNTAX that the source raises for a line is held for the handler like one that
[a message it sends](r:native.calls.send) raises, and the read answers no line. A
condition that a stream raises ends the input; a SYNTAX among them is held, and
the others, NOTREADY at the end of the stream among them, are not told. An item of
a collection that has no string raises its SYNTAX for that item alone, and a read of
all lines then answers none.

```rexx
call fxaddwriter 'N4ZQJ'
call one 'in in in', .n4zqb~new('SYNTAX')
call one 'in in clear in', .n4zqb~new('SYNTAX')
call one 'rest', .n4zqb~new('SYNTAX')
call one 'in in in', .n4zqb~new('HALT')
call one 'in in in', .array~of('a', .n4zqo~new, 'c')
call one 'rest clear in', .array~of('a', .n4zqo~new, 'c')
exit
one:
  signal on syntax
  read = .array~new
  rc = 'none'
  address n4zqj arg(1) with input using (arg(2)) output using (read)
  say arg(1) '=>' read~makestring('l', ' ') 'rc' rc
  return
syntax:
  say arg(1) '=>' read~makestring('l', ' ') condition('o')~code
  return
::class n4zqb inherit InputStream
::method init
  expose kind n
  use arg kind
  n = 0
::method lineIn
  expose kind n
  n = n + 1
  if n = 2 then do
    if kind = 'SYNTAX' then raise syntax 93.900 array('bad line')
    raise halt return 'lost'
  end
  return 'line' n
::class n4zqo
::method makeString
  raise syntax 93.901 array(1)
::requires 'specfixture' LIBRARY
```

```output
in in in => in=line 1 in=nothing in=nothing 93.900
in in clear in => in=line 1 in=nothing in=nothing rc 5
rest => rest=line 1/ 93.900
in in in => in=line 1 in=nothing in=nothing rc 5
in in in => in=a in=nothing in=c 93.901
rest clear in => rest=nothing in=c rc 5
```

r[native.handlers.redirected.condition]
A SYNTAX that a target raises for a line is held for the handler like one that
[a message it sends](r:native.calls.send) raises. The handler can clear it, a
condition that comes later replaces it, and the lines that the handler writes after
it still reach their targets, but those behind it in the same buffer do not. Any
other condition that a trap of the code which sent the command takes is raised there
once the handler has returned, whatever the handler raises or answers, and no line
that it writes later reaches a target.

```rexx
call fxaddwriter 'N4ZQW'
do command over 'out=bad', 'out=bad out=x err=y', 'out=bad raise=HALT',,
    'out=bad clear out=x', 'buffer=bad/x out=y', 'out=user', 'out=user out=x raise=HALT'
  call one command
end
exit
one:
  signal on any
  lines = .array~new
  target = .target~new(lines)
  rc = 'none'
  address n4zqw arg(1) with output using (target) error using (lines)
  say arg(1) '=>' rc lines~makestring('l', ' ')
  return
any: say arg(1) '=>' condition('c') rc lines~makestring('l', ' ')
  return
::class target inherit OutputStream
::method init
  expose lines
  use arg lines
::method lineOut
  expose lines
  use arg line
  lines~append(line)
  if line = 'bad' then raise syntax 93.900 array('bad line')
  if line = 'user' then raise user full return 1
  return 0
::requires 'specfixture' LIBRARY
```

```output
out=bad => SYNTAX 93 bad
out=bad out=x err=y => SYNTAX 93 bad x y
out=bad raise=HALT => HALT 5 bad
out=bad clear out=x => 5 bad x
buffer=bad/x out=y => SYNTAX 93 bad y
out=user => USER FULL none user
out=user out=x raise=HALT => USER FULL none user
```

r[native.handlers.redirected.deviation.324]
A condition that a handler raises stays raised when the handler then reads or
writes a line of the redirections: the trap or the report of the code that sent the
command gets it once the handler has returned. ooRexx drops it at the read or the
write, unless it is a SYNTAX, and nothing tells the program or the handler. A
condition that a trap takes at a read or a write ([the condition
rule](r:native.handlers.redirected.condition)) lets the handler run to its return,
as [one that a message raises](r:native.calls.send.deviation.324) does, where ooRexx
leaves the handler at once.

```rexx
call fxaddwriter 'N5ZQW'
.local~target = .n5zqt~new
do command over 'raise=HALT out=x', 'raise=USER_X err=x', 'raise=HALT buffer=x', 'out=user see',,
    'in see'
  call one command
end
exit
one:
  signal on any
  rc = 'none'
  address n5zqw arg(1) with input using (.array~of(.object)),
    output using (.local~target) error using (.array~new)
  say arg(1) '=>' rc
  return
any:
  say arg(1) '=>' condition('c') rc
  return
::class n5zqt inherit OutputStream
::method lineOut
  if arg(1) = 'user' then raise user full return 1
  return 0
::method see
  say 'seen'
::requires 'specfixture' LIBRARY
```

```output
raise=HALT out=x => HALT 5
raise=USER_X err=x => USER_X 5
raise=HALT buffer=x => HALT 5
seen
out=user see => USER FULL none
seen
in see => NOSTRING none
```

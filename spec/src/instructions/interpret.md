---
element: INTERPRET
kind: instruction
syntax: "INTERPRET expression"
ansi: "6.3.2.62, 8.3.10"
rexxref: "Keyword Instructions > INTERPRET"
deviations: [51, 66, 76, 199]
---

# INTERPRET

INTERPRET evaluates an expression and runs the string that results as
instructions, at the place where the INTERPRET stands. The instructions of the
text are those of the clause's own routine, method or program: they read and
assign its variables, take its arguments and use its settings. The text is
program text without a file around it, so it has no lines and no labels, and
it must hold only whole constructs. This page specifies what the text may
hold, how it is run, how control leaves it and what errors it raises.

## Running the text

r[instr.interpret.run]
INTERPRET evaluates its expression, takes the string value of the result and
runs it as a sequence of clauses, from the first to the last. When the last
has run, the clause after the INTERPRET runs. The text may hold any
instruction, including another INTERPRET, and the instruction may be written
in any case, over any number of clauses separated by semicolons. The
expression is an ordinary [expression](r:expr.index.value), so a text is
often built from pieces.

```rexx
slot = 'total'
interpret slot '= 6 * 7'
say total
interpret 'p = 1; q = p + 1'
say p q
interpret 'say' 1 + 1
interpret 'do 2; say "loop"; end'
interpret 'interpret "z = 9"'
say z
```

```output
42
1 2
2
loop
loop
9
```

r[instr.interpret.empty]
A text that holds no clause, because it is the null string, blanks, one or
more comments or a bare semicolon, does nothing. An INTERPRET with no
expression after the keyword raises `SYNTAX 35.912`, which a program file
raises when it is read, so that it runs nothing and exits with 221. An error
in the expression is raised before any text is read.

```rexx
interpret ''
interpret '   '
interpret '/* only a comment */'
interpret '-- a line comment'
interpret ';'
say 'nothing happened'
signal on syntax name e
interpret 1 / 0
e: say condition('o')~code
call try 'interpret'
exit
try:
  signal on syntax name e2
  interpret arg(1)
  say 'ok' arg(1)
  return
e2: say condition('o')~code '<=' arg(1)
  return
```

```output
nothing happened
42.3
35.912 <= interpret
```

```rexx
say 'before'
interpret
```

```output rc=221
```

## Scope

r[instr.interpret.scope]
The text runs in the scope of the code that holds the INTERPRET. A variable
that the text sets is set for the code after the INTERPRET, a variable that
the text drops is dropped, and the text reads the arguments of the routine
through `ARG` and `PARSE ARG`. In a method, the text sees the object variables
that the method exposed and the method's `SELF`. A NUMERIC setting that the
text makes stays in force for the code after the INTERPRET, and so does
[an ADDRESS setting](r:bif.address.scope.interpret).

```rexx
numeric digits 12
interpret 'numeric digits 5; v = 1 / 3'
say digits() v
call sub 'one', 'two'
say digits() v
o = .box~new
o~go
exit
sub:
  interpret 'say arg(1) arg(2) arg()'
  interpret 'parse arg p, q; w = p || q; numeric digits 3'
  say p q w digits()
  interpret 'drop p'
  say symbol('p') symbol('w')
return
::class box
::method init
  expose n
  n = 5
::method go
  expose n
  interpret 'n = n + 1; say n self~class~id'
  say n
```

```output
5 0.33333
one two 2
one two onetwo 3
LIT VAR
5 0.33333
6 BOX
6
```

## Translation and running

r[instr.interpret.whole]
The text is read as a whole before its first clause runs. An error of the kind
that [a program file](r:lex.index.read-first) raises when it is read, such as
an expression that cannot be read, an unterminated string or comment, a label,
a [directive](r:dir.index.directive) or an unbalanced construct, is raised
before any clause of the text runs, so the clauses before the faulty one do
nothing. An error that a clause raises when it runs, such as a zero divisor or
a missing routine, is raised when that clause runs, and the clauses before it
have run.

```rexx
call try 'say "first"; say 2 +'
call try 'say "first"; say "open'
call try 'say "first"; say 1 2 )'
call try 'say "first"; end'
call try 'say "first"; x = 1 / 0'
call try 'say "first"; call nosuchroutine'
call try 'say "first"; signal nolabel'
call try 'say "first"; if 2 then nop'
exit
try:
  signal on syntax name e
  interpret arg(1)
  say 'ok' arg(1)
  return
e: say condition('o')~code '<=' arg(1)
  return
```

```output
35.1 <= say "first"; say 2 +
6.3 <= say "first"; say "open
37.2 <= say "first"; say 1 2 )
10.1 <= say "first"; end
first
42.3 <= say "first"; x = 1 / 0
first
43.1 <= say "first"; call nosuchroutine
first
16.1 <= say "first"; signal nolabel
first
34.1 <= say "first"; if 2 then nop
```

r[instr.interpret.lines]
The text has no line ends. A line feed or a carriage return in it, which is
what [a program file](r:lex.index.read-first) would read as the end of a
line, raises `SYNTAX 13.1` when the text is read, and so does a result that
the conversion makes into several lines, such as an `Array`. A `--` comment
therefore runs to the end of the whole text and hides what follows it, even
after a semicolon, and a comma at the very end of the text is accepted.

```rexx
call try 'say 1' || '0a'x || 'say 2'
call try 'say 1' || '0d'x || 'say 2'
call try 'say 3 -- c; say 4'
call try 'say 5,'
call try 'interpret .array~of("say 6", "say 7")'
exit
try:
  signal on syntax name e
  interpret arg(1)
  say 'ok' arg(1)
  return
e: say condition('o')~code
  return
```

```output
13.1
13.1
3
ok say 3 -- c; say 4
5
ok say 5,
13.1
```

r[instr.interpret.complete]
Every DO, IF and SELECT that the text opens must end inside it, and the text
may not hold the end of a construct that began outside it. A simple DO with no
END raises `SYNTAX 14.1`, a SELECT with no END `14.2`, and a loop with no END
`14.5`. An IF with no THEN raises `18.1`, a THEN with no instruction after it
`14.3` and an ELSE with none `14.4`. An END with no construct to end is [a
part out of place](r:instr.index.parts), and so is an END that would close a
loop around the INTERPRET. A THEN, an ELSE, a WHEN and an OTHERWISE with no IF
or SELECT before it are too. Complete constructs run as they do in a program.

```rexx
interpret 'do 2; say "a"; end'
interpret 'if 1 then say "t"; else say "e"'
interpret 'select; when 0 then say 0; otherwise say "o"; end'
signal on syntax name outer
do 2
  interpret 'end'
end
outer: say condition('o')~code
call try 'do; say 1'
call try 'select; when 1 then say 1'
call try 'do 2'
call try 'do i = 1 to 2; say 1'
call try 'if 1'
call try 'if 1 then'
call try 'if 1 then say 1; else'
call try 'end'
call try 'then say 1'
call try 'else say 1'
call try 'when 1 then say 1'
call try 'otherwise say 1'
exit
try:
  signal on syntax name e
  interpret arg(1)
  say 'ok' arg(1)
  return
e: say condition('o')~code '<=' arg(1)
  return
```

```output
a
a
t
o
10.1
14.1 <= do; say 1
14.2 <= select; when 1 then say 1
14.5 <= do 2
14.5 <= do i = 1 to 2; say 1
18.1 <= if 1
14.3 <= if 1 then
14.4 <= if 1 then say 1; else
10.1 <= end
8.1 <= then say 1
8.2 <= else say 1
9.1 <= when 1 then say 1
9.2 <= otherwise say 1
```

r[instr.interpret.labels]
The text may not hold a label or a directive. A label raises `SYNTAX 47.1`, as
[the label rule](r:lex.clauses.label) says, and a clause that starts with `::`
raises `SYNTAX 99.914`, wherever in the text it stands. Where a THEN is due, or an
instruction after a THEN, an ELSE, an OTHERWISE or a FINALLY, the `::` raises
[what it raises there in a program](r:instr.trace.text.error). All are raised
before any clause of the text runs.

```rexx
call try 'say "first"; lab: say 2'
call try 'lab:'
call try '::class foo'
call try 'say "first"; ::method m'
call try '::requires "x.rex"'
call try 'if 1 then ::routine r'
call try 'if 1; ::routine r'
exit
try:
  signal on syntax name e
  interpret arg(1)
  say 'ok' arg(1)
  return
e: say condition('o')~code '<=' arg(1)
  return
```

```output
47.1 <= say "first"; lab: say 2
47.1 <= lab:
99.914 <= ::class foo
99.914 <= say "first"; ::method m
99.914 <= ::requires "x.rex"
14.3 <= if 1 then ::routine r
18.1 <= if 1; ::routine r
```

## Leaving the text

r[instr.interpret.transfer]
An instruction of the text that moves control moves it for the code that holds
the INTERPRET. A `RETURN` returns from that routine or method with its value,
or ends the program, and the clauses after the INTERPRET do not run. An `EXIT`
does what it would do where the INTERPRET stands, as [the EXIT
rules](r:instr.exit.program) say. In the main program and in an internal
routine of it, it ends the program with its value as the exit code. In a
method or a [`::ROUTINE`](r:dir.routine.create), it ends only that unit, and
the value goes to the sender or the caller as [the rule for a
unit](r:instr.exit.unit) says. A `SIGNAL` to a label of the program leaves the
text and any active DO, IF or SELECT, and sets `SIGL` to the number of the
line of the INTERPRET clause, as it would for a SIGNAL written there.

```rexx
say f(5)
call sub
say 'sigl' sigl result
interpret 'signal lab; say "no"'
say 'not run'
lab: say 'at lab' sigl
say 'method' .box~new~run
say 'routine' later()
interpret 'exit 3'
say 'not run'
f: interpret 'return arg(1) * 2'
say 'not run'
sub: return 'from sub'
::class box
::method run
  interpret 'exit "from method"'
  say 'not run'
::routine later
  interpret 'exit "from routine"'
  say 'not run'
```

```output rc=3
10
sigl 2 from sub
at lab 4
method from method
routine from routine
```

r[instr.interpret.result]
INTERPRET does not set `RESULT` and does not drop it, and an instruction of
the text that sets or drops `RESULT`, such as a CALL, does it for the code
that holds the INTERPRET.

```rexx
result = 'keep'
interpret 'nop'
interpret 'z = 1'
say result
interpret 'call giver "x"'
say result
interpret 'call quiet'
say symbol('result')
exit
giver: return arg(1)'!'
quiet: return
```

```output
keep
x!
LIT
```

r[instr.interpret.loop]
A LEAVE or ITERATE in the text refers to a loop that the text itself holds. A
loop of the code around the INTERPRET is out of reach: the instruction raises
`SYNTAX 28.1` for a LEAVE and `28.2` for an ITERATE with no name, and `28.3`
and `28.4` when the instruction names a loop, even in the body of a loop. A
simple DO group is not a loop, as [the LEAVE rule](r:instr.leave.target) says.
The text may not hold a [PROCEDURE](r:instr.procedure.first), an
[EXPOSE](r:instr.expose.first), a [USE LOCAL](r:instr.use.local.place), a
[GUARD](r:instr.guard.method), a [FORWARD](r:instr.forward.method) or a
[REPLY](r:instr.reply.method). Each page says what it raises there. In the
example, an EXPOSE and a REPLY raise when the text is read, so that no clause
of the text runs.

```rexx
signal on syntax name e1
do i = 1 to 3
  say 'loop' i
  interpret 'if i = 2 then leave'
end
e1: say condition('o')~code i
signal on syntax name e2
do j = 1 to 3
  say 'loop' j
  interpret 'if j = 2 then iterate j'
end
e2: say condition('o')~code j
signal on syntax name e3
call r1
e3: say condition('o')~code
exit
r1: interpret 'procedure expose x'
```

```output
loop 1
loop 2
28.1 2
loop 1
loop 2
28.4 2
17.1
```

```rexx
call try 'do 3; if 1 then leave; end; say "after leave"'
call try 'do k = 1 to 2; interpret "iterate k"; say "k" k; end'
call try 'do i = 1 to 2; interpret "leave i"; end'
call try 'do; leave; end'
call try 'iterate'
call try 'say "first"; expose x'
call try 'say "first"; reply 1'
exit
try:
  signal on syntax name e
  interpret arg(1)
  say 'ok' arg(1)
  return
e: say condition('o')~code '<=' arg(1)
  return
```

```output
after leave
ok do 3; if 1 then leave; end; say "after leave"
28.4 <= do k = 1 to 2; interpret "iterate k"; say "k" k; end
28.3 <= do i = 1 to 2; interpret "leave i"; end
28.1 <= do; leave; end
28.2 <= iterate
99.908 <= say "first"; expose x
99.924 <= say "first"; reply 1
```

## Errors

r[instr.interpret.error]
An error in the text is a `SYNTAX` condition raised at the INTERPRET clause.
`SIGL` is the number of the line on which that clause begins, whichever line
of the text the error is in and however many lines the clause spans. A
program that does not trap the condition ends with the exit code that the
error gives, as for any other error. Its report names the code running the
INTERPRET as it names that code's own clauses, such as a method built from
strings by the method's name, which the condition object's `PROGRAM` entry
holds, as the third example shows.

```rexx
signal on syntax name e1
interpret 'say 1; x = 1 / 0'
e1: say condition('o')~code sigl
signal on syntax name e2
interpret 'say "x"' ,
  'say 2 +'
e2: say condition('o')~code sigl
signal on syntax name e3
interpret 'say 1 2 )'
e3: say condition('o')~code sigl
```

```output
1
42.3 2
35.1 5
37.2 9
```

```rexx
say 'before'
interpret 'x = 1 / 0'
```

```output rc=214
before
```

```rexx
signal on syntax
o = .worker~new(.method~new('run', 'say "start"; interpret "x = 1; reply 5"'))
say o~run
exit
syntax:
  c = condition('o')
  say c~code c~message
  say c~program c~position
  do line over c~traceback
    say line
  end
::class worker
::method init
  use arg code
  self~setMethod('RUN', code)
```

```output
start
99.924 INTERPRET data must not contain REPLY.
run 1
     1 *-* reply 5
     1 *-* interpret "x = 1; reply 5"
     3 *-* say o~run
```

## Deviations

r[instr.interpret.deviation.76]
The condition object of a `SYNTAX` error that arises while the text is
translated names the package that holds the INTERPRET. The object that its
`PACKAGE` method answers is the one that `.context~package` answers in the
code. In ooRexx the object is another package that has the same name.

```rexx
signal on syntax name e
interpret 'say 1 +'
e: c = condition('o')
say c~code (c~package == .context~package)
```

```output
35.1 1
```

r[instr.interpret.deviation.51]
Inside the text, `.RS` and `.CONTEXT~RS` answer the same value: the return
code that a command in the text has just set. In ooRexx the method answers
the value that the caller had before the INTERPRET until the text ends, and
`.RS` answers the new value at once.

```rexx
'true'
interpret '"false"; say .rs .context~rs'
say .rs .context~rs
```

```output
1 1
1 1
```

r[instr.interpret.deviation.66]
A trap that `SIGNAL ON` enabled, and whose label does not exist, raises
`SYNTAX 16.1` when its condition occurs, as the conditions chapter specifies.
When the condition occurs in the text of an INTERPRET, the condition has one
stack frame, of the type `PROGRAM`, and its name is the name of the program.
In ooRexx the name of that frame is the null string.

```rexx
signal on syntax name e
signal on novalue name nolabel
interpret 'a = undefinedvar'
e: c = condition('o')
f = c~stackFrames~firstItem
say c~code c~stackFrames~items f~type (f~name == .context~package~name)
```

```output
16.1 1 PROGRAM 1
```

r[instr.interpret.pending.handlers]
A clause of the text of an INTERPRET that raises a condition a CATCH or
FINALLY clause takes, and conditions that `CALL ON` traps took, owes the
handlers of those traps as a clause written directly does: they run where the
CATCH clause starts ([`r[instr.catch.handlers]`](r:instr.catch.handlers)), or
where the FINALLY clause starts that the block is left through
([`r[instr.finally.handlers]`](r:instr.finally.handlers)), called from the
INTERPRET clause, whose line `SIGL` has.

```rexx
call on notready
do
  interpret "x = linein('no-such-file.txt') || (1/0)"
catch syntax
  say 'caught'
end
exit
notready:
  say 'handler' sigl
  return
```

```output
handler 3
caught
```

```rexx
call on notready
do
  do
    interpret "x = linein('no-such-file.txt') || (1/0)"
  finally
    say 'fin'
  end
catch syntax
  say 'caught' rc
end
exit
notready:
  say 'handler' sigl
  return
```

```output
handler 4
fin
caught 42
```

r[instr.interpret.deviation.199]
A condition that a `CALL ON` trap took while the handlers owed by the last
clause of the text of an INTERPRET ran, and that is still waiting when the
text ends, is owed by the INTERPRET clause: its handler is called at the
INTERPRET clause's own boundary, and an internal routine sees the INTERPRET
clause's line in `SIGL`. This holds where the text ends with a RETURN too,
which ends the INTERPRET clause's routine after that boundary, and where it
ends with a SIGNAL, which goes to its label after that boundary, as the second
and third examples show. Where it ends with an EXIT, the condition is dropped.
A HALT that a host asks for at that boundary is one such condition, so its
`CALL ON HALT` handler runs. So is a HALT that a host asks for while the last
clause of the text runs, as when a signal ends a wait in that clause
([`r[conc.halt.deviation.10]`](r:conc.halt.deviation.10)), though that clause
owes no handler: its `CALL ON HALT` handler runs at the INTERPRET clause's
boundary, as the fourth example shows. ooRexx does this, for a condition the
handlers took and for such a HALT alike, only where the host has a halt exit
installed. With none, as here, it defers that condition, and such a HALT, to the next condition that a
`CALL ON` trap takes in the same activation, and loses it when the activation
ends first, so the first three examples print no `h2` line and the fourth
prints no `halt` line (Deviation 199).

```rexx
call on user c1 name h1
call on user c2 name h2
interpret 'zq = raiser()'
say 'after' zq
exit
raiser:
  raise user c1 return 5
h1:
  say 'h1' sigl
  raise user c2 return 1
h2:
  say 'h2' sigl
  return
```

```output
h1 3
h2 3
after 5
```

```rexx
call on user c1 name h1
call on user c2 name h2
say 'after' sub()
exit
sub:
  interpret 'return raiser()'
raiser:
  raise user c1 return 5
h1:
  say 'h1' sigl
  raise user c2 return 1
h2:
  say 'h2' sigl
  return
```

```output
h1 6
h2 6
after 5
```

```rexx
call on user c1 name h1
call on user c2 name h2
interpret 'signal value raiser()'
say 'not reached'
exit
raiser:
  raise user c1 return 'LAB'
lab:
  say 'at lab' sigl
  exit
h1:
  say 'h1' sigl
  raise user c2 return 1
h2:
  say 'h2' sigl
  return
```

```output
h1 3
h2 3
at lab 3
```

```rexx
f = SysTempFileName('interpret-halt-????.rex')
do line over .resources~child
  call lineout f, line
end
call lineout f
address system 'rexx' f with output stem out.
do i = 1 to out.0
  say out.i
end
call SysFileDelete f
::resource child
call on halt
address system '(sleep 0.2; kill -INT $PPID) >/dev/null 2>&1 &'
n = 0
interpret 'x = SysSleep(60)'
n = 1
say 'end' n 'sleep answered' x
exit
halt:
  say 'halt' sigl n
  return
::END
```

```output
halt 4 0
end 1 sleep answered 4
```

> **Note.** As in the examples of [the signal rule](r:conc.halt.signal), a
> second interpreter runs the program that sends the signal; its text is the
> `::RESOURCE`. The command starts a shell in the background that sends
> SIGINT to the interpreter while the `SysSleep` in the last clause of the
> text waits; the signal ends that wait.

r[instr.interpret.settings.transfer]
A TRACE or ADDRESS setting that the text makes stays in force when a condition
or an EXIT ends the text, as it does when the text ends in any other way ([the
TRACE setting](r:bif.trace.scope), [the ADDRESS
setting](r:bif.address.scope.interpret)). A CATCH or FINALLY clause that the
end of the text runs in the code that holds the INTERPRET, the label that a
`SIGNAL ON` trap goes to, and the code after them, run with that setting.

```rexx
do
  interpret "address foo; raise syntax 40.4"
catch syntax
  say address()
end
```

```output
FOO
```

r[instr.interpret.settings.trap]
The enclosing CATCH, FINALLY and SIGNAL clauses observe the settings established by the interpreted text in the following cases.

```rexx
address bar
do
  interpret 'trace r; address foo; x = 1 / 0'
catch syntax
  say 'catch' trace() address()
end
trace off; address bar
signal on syntax
do
  interpret 'trace l; address baz; raise syntax 40.1 array("F")'
finally
  say 'finally' trace() address()
end
syntax:
  say 'trap' trace() address()
```

```output
catch R FOO
finally L BAZ
trap L BAZ
```

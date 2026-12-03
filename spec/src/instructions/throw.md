---
element: THROW
kind: instruction
syntax: "THROW condition [DESCRIPTION expr] [ADDITIONAL expr | ARRAY (expr, ...)]"
rexxref: "Keyword Instructions > THROW"
deviations: [173]
---

# THROW

THROW raises a condition that travels outward from the code that runs it, from
each caller to its caller, until a CATCH clause or a SIGNAL ON trap takes it.
Unlike a condition that [RAISE](raise.md) raises, it does not end the code that
runs it before it is offered: the code that holds the THROW is the first to be
offered it, and every level it then leaves is offered it in turn. A thrown
condition that nothing takes ends the program with an error. This page
specifies the form of the clause, where the condition goes, what the program
reads from it, how it is reported when nothing takes it, and the PROPAGATE form
that throws a condition being handled. What CATCH does with a condition it
takes is [CATCH](catch.md)'s, and what a trap does is [the conditions
chapter](../conditions/index.md)'s.

## The clause

r[instr.throw.form]
THROW is followed by a condition word: ERROR, FAILURE, HALT, LOSTDIGITS,
NOMETHOD, NOSTRING, NOTREADY, NOVALUE, PROPAGATE, SYNTAX or USER, in any case.
ERROR and FAILURE are followed by the return code, which may be written with a
sign ([the signed code rule](r:instr.raise.signed)), SYNTAX by the error number,
and USER by the name of the condition, as for RAISE ([the form rule of
RAISE](r:instr.raise.form)). The options are those of RAISE except RETURN and
EXIT, in any order: DESCRIPTION, and one of ADDITIONAL and ARRAY. Each value
after a condition word or an option is a single term, so an expression with an
operator in it is written in parentheses. A clause that starts with THROW and
goes on with `=` or `:` is an assignment or a label ([the keyword
rule](r:instr.index.keywords)).

```rexx
do
  throw user badInput description ('line' 3 'has no "="') array (3, 'x')
catch c = user badinput
  say c~condition '|' c~description '|' c~additional~items
end
throw = 'a variable'; say throw
```

```output
USER BADINPUT | line 3 has no "=" | 2
a variable
```

r[instr.throw.errors]
A THROW with nothing after it, or with a string in the place of the condition
word, raises `SYNTAX 20.937`; `USER` with no name after it raises `20.915`; a
word that is not a condition word, `ANY` included, and a number or a name such
as `.nil` in its place, raise `25.940`; an option
that is not one of THROW's, RETURN and EXIT included, or anything else after a
complete option raises `25.941`; DESCRIPTION given twice raises `25.908`, and
ADDITIONAL or ARRAY given twice, or both given, `25.909`; DESCRIPTION or
ADDITIONAL with no value raises `35.938` or `35.939`; ARRAY with no `(` after
it raises `35.924`; and ERROR, FAILURE or SYNTAX with no value raises `35.1`.
These errors are found when the program is read, as [the rule for a program
that is read](r:lex.index.read-first) says.

```rexx
call try 'throw'
call try 'throw "user"'
call try 'throw user'
call try 'throw any'
call try 'throw 5'
call try 'throw .nil'
call try 'throw user x return 1'
call try 'throw user x description "a" || "b"'
call try 'throw user x description "a" description "b"'
call try 'throw user x array (1) additional (2)'
call try 'throw user x description'
call try 'throw user x additional'
call try 'throw user x array 1'
call try 'throw syntax'
exit
try:
  signal on syntax name e
  r = .routine~new('t', arg(1))
  say arg(1) '=> ok'
  return
e: say arg(1) '=>' condition('o')~code
  return
```

```output
throw => 20.937
throw "user" => 20.937
throw user => 20.915
throw any => 25.940
throw 5 => 25.940
throw .nil => 25.940
throw user x return 1 => 25.941
throw user x description "a" || "b" => 25.941
throw user x description "a" description "b" => 25.908
throw user x array (1) additional (2) => 25.909
throw user x description => 35.938
throw user x additional => 35.939
throw user x array 1 => 35.924
throw syntax => 35.1
```

r[instr.throw.number]
The value after SYNTAX is checked when the clause runs, before DESCRIPTION,
ADDITIONAL and ARRAY are evaluated, by the rules that RAISE applies to its
value ([the number rule of RAISE](r:instr.raise.number)): a value that is not
an error number raises `SYNTAX 33.905`, and one that names no error the
interpreter has a message for raises `SYNTAX 98.940`. Either is raised in the
code that holds the clause, as an error of that clause. A value that names an
error with a message is thrown as that error, `33.904` and `98.941` included.

```rexx
call try '42.3.1'
call try '-1'
call try '42.30'
call try '42.999'
call try '33.904'
call try '98.941'
exit
try:
  signal on syntax name e
  throw syntax (arg(1)) description (show())
e: say arg(1) '=>' condition('o')~code
  return
show: say 'evaluated'; return 'd'
```

```output
42.3.1 => 33.905
-1 => 33.905
42.30 => 98.940
42.999 => 98.940
evaluated
33.904 => 33.904
evaluated
98.941 => 98.941
```

## Where the condition goes

r[instr.throw.propagation]
The condition is raised where the THROW runs, as an error of that clause would
be. The code that holds the clause is offered it first: an active CATCH clause
that names it takes it, as [the precedence rule of
CATCH](r:instr.catch.precedence) says, and otherwise a SIGNAL ON trap for it,
or for ANY, does. A CALL ON trap never takes a thrown condition, nor does a
SIGNAL ON SYNTAX trap a thrown condition other than SYNTAX. When nothing takes
it, the code ends, the FINALLY clauses of the blocks it leaves run as
[the order rule of FINALLY](r:instr.finally.order) says, and the caller then
receives the condition at the clause that started the code, and offers it
in the same way. An internal routine, an external routine, a method, the text of an
INTERPRET and a routine or method that a built-in method or function runs, a
comparator that `sortWith` sends, an `INIT`, a `STRING` or an `UNKNOWN` method
for example, are each such code, and so is a method that `Message~send` runs.

```rexx
call on user late name never
signal on user late name outer
call level1
say 'not reached'
exit
never: say 'CALL ON ran'; return
outer: say 'outer trap' condition('i') sigl
  exit
level1: procedure
  do
    call level2
  finally
    say 'level1 finally'
  end
  return
::routine level2
  .array~of(2, 1)~sortWith(.cmp~new)
::class cmp
::method compare
  do
    throw user late
  catch user other
    say 'not this clause'
  end
```

```output
level1 finally
outer trap SIGNAL 11
```

r[instr.throw.kind]
A thrown condition is not converted on its way: a NOVALUE is still a NOVALUE
where `::OPTIONS NOVALUE SYNTAX` is in force, a HALT or a NOMETHOD that no trap
of a level takes is not turned into an error there, and a NOVALUE, LOSTDIGITS
or NOSTRING that no trap of a level takes is not ignored there: each goes on to
the caller as it is.

```rexx
signal on halt name h
call r
exit
h: say 'HALT reached the main program' condition('o')~thrown
  exit
::routine r
  do
    call r2
  catch c = novalue
    say 'NOVALUE kept its name' c~thrown
  end
  throw halt
::routine r2
  throw novalue
::options novalue syntax
```

```output
NOVALUE kept its name 1
HALT reached the main program 1
```

## What the program reads

r[instr.throw.information]
A CATCH clause or a trap that takes a thrown condition sets the condition
information as for any condition it takes, and `THROWN` in the condition object
is `1` ([the thrown rule](r:cond.information.object.thrown)). `POSITION` is the
line of the THROW. `SIGL` is the line of the clause that the taking code was running: the
THROW itself when that code ran it, which includes a trap that an internal
routine inherited, and otherwise the clause that called outward toward it. `PROPAGATED` is `1` when the condition has left a level before
it was taken, except that a CATCH clause sees `0` for a condition that left
only internal routines, as it does for a SYNTAX error.

```rexx
do
  throw user here
catch c = user here
  say 'same level' sigl c~position c~propagated c~thrown
end
do
  call inner
catch c = user inner
  say 'internal' sigl c~position c~propagated
end
do
  call outer
catch c = user outer
  say 'routine' sigl c~position c~propagated condition('i')
end
exit
inner: procedure
  throw user inner
::routine outer
  throw user outer
```

```output
same level 2 2 0 1
internal 7 18 0
routine 12 20 1 CATCH
```

r[instr.throw.syntax]
THROW SYNTAX raises the error that its number names, with the message that
ADDITIONAL or ARRAY fill in, as [the SYNTAX rule of RAISE](r:instr.raise.syntax)
says, but where the THROW runs: a SIGNAL ON SYNTAX trap of that code, an
inherited one included, takes it before any caller does. A DESCRIPTION is kept
in the condition object and is not part of the message. Nothing taking it, it
is reported as that error.

```rexx
signal on syntax name s
call r
exit
s: o = condition('o')
  say o~code o~thrown sigl o~description (pos('kept', o~message) = 0)
  exit
r: procedure
  throw syntax 42.3 description 'kept'
```

```output
42.3 1 8 kept 1
```

```rexx
say 'start'
throw syntax 40.1 array ('NOWHERE') description 'not in the report'
```

```output rc=216
start
```

## When nothing takes it

r[instr.throw.untrapped]
A thrown condition other than SYNTAX that leaves the main program, or the code
that a started message or the rest of a method after REPLY runs, is reported
as `SYNTAX 4.901` when its description is a string that is not null, the
message naming the condition and holding the description whole, and as
`SYNTAX 4.1`, naming the condition, otherwise. The traceback has a line for
the THROW and for each clause that called outward from there, and the program
ends with the return code of error 4.

```rexx
say 'start'
call r
say 'not reached'
exit
r: procedure
  throw user badConfig description 'no port in the file'
```

```output rc=252
start
```

> A description that THROW PROPAGATE gives counts the same way: here it is the
> null string, so the report is `SYNTAX 4.1` although the condition was first
> thrown with a description that is not null.

```rexx
.traceoutput~destination(.errorCodes~new)
do
  throw user x description 'first'
catch user x
  throw propagate description ''
end
::class errorCodes
::method unknown
  use arg name, args
  parse value args[1] with first code .
  if first == 'Error' & code \== '4' then .output~lineout(code)
```

```output rc=252
4.1:
```

> With no DESCRIPTION on the clause, the description that counts is the one the
> condition was raised with, by RAISE as by THROW, whether a CATCH clause or the
> handler of a trap took it. A change that a handler makes to the `DESCRIPTION`
> entry of the condition object does not reach the report: here the report is
> `SYNTAX 4.901`, with the description `no port`.

```rexx
.traceoutput~destination(.errorCodes~new)
do
  call r
catch user stop
  condition('o')~description = .object~new
  throw propagate
end
::routine r
  raise user stop description 'no port'
::class errorCodes
::method unknown
  use arg name, args
  parse value args[1] with first code .
  if first == 'Error' & code \== '4' then .output~lineout(code)
```

```output rc=252
4.901:
```

r[instr.throw.threads]
A thrown condition that nothing takes in the code a started message runs ends
that code, and the message has an error whose condition object is the thrown
one: `RESULT` throws it again where it is asked for, with `PROPAGATED` `1`.
After REPLY, the rest of the method runs on another activity, where a CATCH
clause or a trap of the method can still take the condition; one that nothing
takes there is reported and ends that activity alone. A thrown condition that
nothing takes in an `UNINIT` method is dropped.

```rexx
.local~shown = .EventSemaphore~new
m = .worker~new~start('run')
do
  x = m~result
catch c = user stop
  say 'result threw' c~thrown c~propagated m~hasError
end
say .worker~new~early
.shown~post
::class worker
::method run
  throw user stop
::method early
  reply 'answered first'
  .shown~wait
  do
    throw user later
  catch user later
    say 'caught after the reply'
  end
```

```output
result threw 1 1 1
answered first
caught after the reply
```

r[instr.throw.send]
A message whose `send` ends with a thrown condition is settled as one that
ends with an error is ([the settlement rule](r:class.message.send.settled)):
as the condition reaches the code that made the send. A THROW or THROW
PROPAGATE that a FINALLY clause of that code then runs replaces the condition
and leaves the message as it was settled, and so does a `SYNTAX` condition that
replaces a thrown one ([the rule for a replaced
condition](r:class.message.send.settled.replaced)). The condition object that
`errorCondition` answers for a thrown condition has `THROWN` `1` and no
`INSTRUCTION` entry, and what takes the condition does not change it
([fixed](r:class.message.errorcondition.fixed)). ooRexx differs ([Deviation
189](r:class.message.deviation.189)).

```rexx
m = .message~new(.t~new, 'boom')
do
  call sender m
catch c = user late
  say 'caught' c~condition m~hasError m~errorCondition~code
end
m = .message~new(.t~new, 'late')
do
  call divider m
catch c = syntax
  e = m~errorCondition
  say 'caught' c~code e~condition e~thrown e~hasIndex('INSTRUCTION')
end
exit
sender: procedure
  use arg m
  do
    m~send
  finally
    throw user late
  end
divider: procedure
  use arg m
  do
    m~send
  finally
    x = 1/0
  end
::class t
::method boom
  return 1/0
::method late
  throw user late
```

```output
caught USER LATE 1 42.3
caught 42.3 USER LATE 1 0
```

## THROW PROPAGATE

r[instr.throw.propagate]
THROW PROPAGATE throws again the condition that the code holding the clause is
handling, in a CATCH clause or in the handler of a trap, and it is thrown from
where the clause runs. It keeps its name and its entries, `POSITION` included,
and DESCRIPTION, ADDITIONAL or ARRAY on the clause replace those entries, as
for RAISE PROPAGATE ([the replacement rule](r:instr.raise.propagate.replace));
the message of a SYNTAX does not change. `THROWN` is `1`, and `PROPAGATED`
says whether it has left a level since it was thrown again. Reported when
nothing takes it, its traceback is the `TRACEBACK` list of its condition object
as that list stands then, as for RAISE PROPAGATE
([the traceback rule](r:instr.raise.propagate.traceback)): the list holds the
lines of the levels the condition was raised through, and a line the code
handling it added is shown too. With no condition being handled the clause
raises `SYNTAX 98.918`.

```rexx
do
  call r
catch c = notready
  say 'outer' c~description c~thrown c~propagated
end
do
  do
    x = 1 / 0
  catch syntax
    throw propagate description 'divided'
  end
catch c = syntax
  say c~code c~description c~thrown
end
call none
exit
r: procedure
  do
    x = linein('/nonexistent-dir/f')
  catch notready
    throw propagate description 'cannot read'
  end
::routine none
  throw propagate
```

```output rc=158
outer cannot read 1 0
42.3 divided 1
```

r[instr.throw.propagate.position]
The report of a condition that THROW PROPAGATE throws again and nothing
takes names, in its frame, the line of the condition's `POSITION` entry. A
condition with no `POSITION`, as one that a built-in method raises has, is
reported with no line, naming the condition's `PROGRAM` entry, which for such
a condition is `REXX`: its frame is `Error N running REXX:`, with no
`line L` part.

r[instr.throw.propagate.raised]
A condition that RAISE PROPAGATE passed on to the level that takes it has the
report of the clause that first raised it, as its `TRACEBACK` does, whether a
CATCH clause or the handler of a CALL ON or SIGNAL ON trap passed it on. A
THROW PROPAGATE there that nothing takes is reported from that clause, with the
lines of the levels it left on its way and of those it leaves from there, not
from the RAISE PROPAGATE.

```rexx
.traceoutput~destination(.report~new)
do
  call r
catch user boom
  throw propagate
end
::routine r
  do
    call t
  catch user boom
    raise propagate
  end
::routine t
  call u
  return
u: procedure
  raise user boom description 'first'
::class report
::method unknown
  use arg name, args
  parse value args[1] with text
  parse var text first code . 'line ' line ':' .
  if pos('*-*', text) > 0 then .output~lineout(text)
  else if first == 'Error' & code == '4' then .output~lineout('line' line)
```

```output rc=252
    17 *-*   raise user boom description 'first'
    14 *-* call u
     9 *-*   call t
     3 *-*   call r
line 17
```

```rexx
.traceoutput~destination(.report~new)
signal on user boom
call r
exit
boom: throw propagate
::routine r
  call on user boom
  call t
  return
boom: raise propagate
::routine t
  raise user boom description 'first'
::class report
::method unknown
  use arg name, args
  parse value args[1] with text
  parse var text first code . 'line ' line ':' .
  if pos('*-*', text) > 0 then .output~lineout(text)
  else if first == 'Error' & code == '4' then .output~lineout('line' line)
```

```output rc=252
    12 *-* raise user boom description 'first'
     8 *-* call t
     3 *-* call r
line 12
```

```rexx
.traceoutput~destination(.report~new)
do
  call r
catch user boom
  throw propagate
end
::routine r
  signal on user boom
  call t
  return
boom: raise propagate
::routine t
  raise user boom description 'first'
::class report
::method unknown
  use arg name, args
  parse value args[1] with text
  parse var text first code . 'line ' line ':' .
  if pos('*-*', text) > 0 then .output~lineout(text)
  else if first == 'Error' & code == '4' then .output~lineout('line' line)
```

```output rc=252
    13 *-* raise user boom description 'first'
     9 *-* call t
     3 *-*   call r
line 13
```

r[instr.throw.finally]
A THROW in a FINALLY clause ends the clause, and the condition replaces what
was to happen when the clause ended, as any condition raised there does
([the replace rule of FINALLY](r:instr.finally.replace)).

```rexx
say f()
exit
f:
  do
    do
      return 'value'
    finally
      throw user replaced
    end
  catch c = user replaced
    say 'caught' c~condition
  end
  return 'after the block'
```

```output
caught USER REPLACED
after the block
```

r[instr.throw.trace]
The clause is traced as RAISE is: its values are traced as they are
evaluated, each option's under its keyword, as [the order rule of
RAISE](r:instr.raise.order) says. A THROW in a line typed at an interactive
pause, of a condition that the line does not take, is an error of the line:
the pause shows the error that [an untrapped THROW](r:instr.throw.untrapped)
is reported as, and goes on ([the rule for such
lines](r:env.debugging.input.raise)).

```rexx
.traceoutput~destination(.output)
trace i
do
  throw user x description 'why'
catch user x
  nop
end
```

```output
     3 *-* do
     4 *-*   throw user x description 'why'
       >L>     "why"
       >K>     "DESCRIPTION" => "why"
     5 *-* catch user x
     6 *-*   nop
     7 *-* end
```

## Deviations

r[instr.throw.deviation.173]
[The rule for a condition that nothing takes](r:instr.throw.untrapped) reports
`SYNTAX 4.901` for a description that is any instance of String that is not
null. The native API's [`ThrowObject`](r:native.calls.throw-object) throws a
condition object whose `DESCRIPTION` is a number, `1 + 2` or `12`, and nothing
takes it: it reports `4.901` here, and ooRexx reports `SYNTAX 4.1`, because
`ThrowObject` does not convert the description
([Deviation 173](../deviations.md)). An instance of a subclass of String, which
`IsString` refuses, is `SYNTAX 4.1` on both. `THROW` itself takes the string
value of its description, so `throw user x description (1 + 2)` reports `4.901`
on both.

```rexx
.traceoutput~destination(.errorCodes~new)
call r
r: procedure
  d = .directory~new
  d~condition = 'USER BADCOUNT'
  d~description = 1 + 2
  call fxthrowobject d
::requires 'specfixture' LIBRARY
::class errorCodes
::method unknown
  use arg name, args
  parse value args[1] with first code .
  if first == 'Error' & code \== '4' then .output~lineout(code)
```

```output rc=252
4.901:
```

```rexx
.traceoutput~destination(.errorCodes~new)
call r
r: procedure
  d = .directory~new
  d~condition = 'USER BADCOUNT'
  d~description = 12
  call fxthrowobject d
::requires 'specfixture' LIBRARY
::class errorCodes
::method unknown
  use arg name, args
  parse value args[1] with first code .
  if first == 'Error' & code \== '4' then .output~lineout(code)
```

```output rc=252
4.901:
```

```rexx
.traceoutput~destination(.errorCodes~new)
call r
r: procedure
  d = .directory~new
  d~condition = 'USER BADCOUNT'
  d~description = .sub~new('three')
  call fxthrowobject d
::requires 'specfixture' LIBRARY
::class sub subclass string
::class errorCodes
::method unknown
  use arg name, args
  parse value args[1] with first code .
  if first == 'Error' & code \== '4' then .output~lineout(code)
```

```output rc=252
4.1:
```
